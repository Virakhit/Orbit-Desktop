//! Bounded, read-only desktop observation adapter (v2 additive).
//!
//! Every call re-queries operating-system state immediately before returning
//! a record. This module sends no input, writes no frame or UI text to disk,
//! and transmits nothing. Permission, consent, destination binding, and any
//! redaction stay with the core runtime. Frames and UI names live only in the
//! returned in-memory record.

use super::{focus_issue, foreground, handle, layout, owner, pixels, process_integrity};
use orbit_desktop::{
    input::ActivitySnapshot,
    runtime::StopToken,
    screen::{
        validate_frame, CaptureTarget, ChannelState, DisplayId, DisplayScale, ObservationClock,
        ObservationIssue, ObservationMeta, ObservationOutcome, ObservationRecord,
        ObservationRevision, Rect, ScopedPixels, ScreenFrame, TopologyRevision, UiElement,
        UiObservation, UiPatternSet, UiRole, WindowId, WindowIdentity,
    },
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, SRCCOPY,
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::*,
        System::{StationsAndDesktops::*, Threading::*},
        UI::{
            Accessibility::*,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::*,
        },
    },
};

/// Hard cap on captured frame width or height in pixels.
pub const MAX_CAPTURE_DIMENSION: u32 = 8192;
/// Hard cap on captured frame area in pixels.
pub const MAX_CAPTURE_PIXELS: u32 = 20_000_000;
/// Hard cap on UIA elements returned in one observation.
pub const MAX_UI_ELEMENTS: usize = 512;
/// Hard cap on UIA tree depth walked in one observation.
pub const MAX_UI_DEPTH: usize = 24;

/// Which channels an observation request wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ObservationChannels {
    /// Capture scoped pixels in RAM.
    pub pixels: bool,
    /// Read the bounded UIA tree of the target window.
    pub ui: bool,
}

impl ObservationChannels {
    /// Scoped pixels only.
    pub const PIXELS: Self = Self {
        pixels: true,
        ui: false,
    };
    /// UIA elements only.
    pub const UI: Self = Self {
        pixels: false,
        ui: true,
    };
    /// Both channels; each records its own availability.
    pub const BOTH: Self = Self {
        pixels: true,
        ui: true,
    };
}

/// Samples real user activity and foreground ownership for intervention checks.
pub fn activity() -> Result<ActivitySnapshot, ObservationIssue> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        Ok(ActivitySnapshot {
            input_tick: info.dwTime,
            foreground: foreground(),
        })
    } else {
        Err(ObservationIssue::Unknown)
    }
}

/// Verified facts about one foreground ordinary window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowFacts {
    /// Root HWND, owning PID, and process creation time.
    pub identity: WindowIdentity,
    /// Window rectangle in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Display that fully contains the window bounds.
    pub monitor: DisplayId,
    /// Effective scale of that display.
    pub scale: DisplayScale,
    /// Validated topology revision the facts were resolved against.
    pub topology_revision: TopologyRevision,
}

/// Returns true when the foreground desktop is the ordinary input desktop.
pub fn desktop_is_default() -> Result<(), ObservationIssue> {
    unsafe {
        let desktop = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .map_err(|_| ObservationIssue::ProtectedSurface)?;
        let mut name = [0u16; 64];
        let read = GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            128,
            None,
        );
        let _ = CloseDesktop(desktop);
        if read.is_err()
            || !String::from_utf16_lossy(&name)
                .trim_end_matches(char::from(0))
                .eq_ignore_ascii_case("Default")
        {
            return Err(ObservationIssue::ProtectedSurface);
        }
    }
    Ok(())
}

/// Returns true when an executable path names a shell, terminal,
/// credential, elevation, or self surface that this build never targets.
pub fn protected_application(path: &str) -> bool {
    let lower = path.to_lowercase();
    [
        "credential",
        "consent.exe",
        "logonui",
        "winlogon",
        "securityhealth",
        "keepass",
        "password",
        "cmd.exe",
        "powershell",
        "pwsh.exe",
        "windowsterminal",
        "conhost",
        "regedit.exe",
        "mmc.exe",
        "taskmgr",
        "orbit-desktop",
        "lsass.exe",
        "csrss.exe",
        "smss.exe",
        "services.exe",
        "seclogon",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn process_identity(pid: u32) -> Result<(String, u64), ObservationIssue> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .map_err(|_| ObservationIssue::ProtectedSurface)?;
        let mut times = [FILETIME::default(); 4];
        let mut name = [0u16; 2048];
        let mut length = name.len() as u32;
        let ok = process_integrity(process).is_ok()
            && GetProcessTimes(
                process,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            )
            .is_ok()
            && QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(name.as_mut_ptr()),
                &mut length,
            )
            .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return Err(ObservationIssue::ProtectedSurface);
        }
        let created =
            (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
        Ok((String::from_utf16_lossy(&name[..length as usize]), created))
    }
}

fn class_name(window: WindowId) -> String {
    let mut buffer = [0u16; 128];
    let length = unsafe { GetClassNameW(handle(window), &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize]).to_lowercase()
}

/// Verifies that `window` is the focused foreground ordinary window and
/// returns its verified identity, geometry, monitor, and scale.
///
/// Protected, elevated, self, dialog (#32770), terminal/shell, password, and
/// minimized/hidden targets are refused with explicit reason codes. A window
/// spanning more than one display is ambiguous and refused.
pub fn inspect_window(window: WindowId, stop: &StopToken) -> Result<WindowFacts, ObservationIssue> {
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    focus_issue(window)?;
    let pid = owner(window);
    if pid == 0 {
        return Err(ObservationIssue::TargetChanged);
    }
    if pid == unsafe { GetCurrentProcessId() } && !cfg!(test) {
        return Err(ObservationIssue::ProtectedSurface);
    }
    if class_name(window) == "#32770" {
        return Err(ObservationIssue::ProtectedSurface);
    }
    let hwnd = handle(window);
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|_| ObservationIssue::TargetChanged)?;
    let bounds = pixels(rect);
    if bounds.is_empty() {
        return Err(ObservationIssue::TargetChanged);
    }
    if bounds.width > MAX_CAPTURE_DIMENSION
        || bounds.height > MAX_CAPTURE_DIMENSION
        || bounds.width.saturating_mul(bounds.height) > MAX_CAPTURE_PIXELS
    {
        return Err(ObservationIssue::Unsupported);
    }
    let (path, created_at) = process_identity(pid)?;
    if protected_application(&path) {
        return Err(ObservationIssue::ProtectedSurface);
    }
    let topology = layout().map_err(|_| ObservationIssue::TopologyChanged)?;
    let display = topology
        .display_containing_rect(bounds)
        .ok_or(ObservationIssue::AmbiguousTopology)?;
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return Err(ObservationIssue::TargetChanged);
    }
    if unsafe { GetDpiForWindow(hwnd) } == 0 {
        return Err(ObservationIssue::Unsupported);
    }
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    Ok(WindowFacts {
        identity: WindowIdentity::new(window, pid, created_at),
        bounds,
        monitor: display.id,
        scale: display.scale,
        topology_revision: topology.revision(),
    })
}

fn role_from_control_type(control_type: u32) -> UiRole {
    let id = |value: UIA_CONTROLTYPE_ID| value.0 as u32;
    match control_type {
        t if t == id(UIA_ButtonControlTypeId) => UiRole::Button,
        t if t == id(UIA_CheckBoxControlTypeId) => UiRole::CheckBox,
        t if t == id(UIA_RadioButtonControlTypeId) => UiRole::RadioButton,
        t if t == id(UIA_TabItemControlTypeId) => UiRole::TabItem,
        t if t == id(UIA_ListItemControlTypeId) => UiRole::ListItem,
        t if t == id(UIA_MenuItemControlTypeId) => UiRole::MenuItem,
        t if t == id(UIA_HyperlinkControlTypeId) => UiRole::Hyperlink,
        t if t == id(UIA_EditControlTypeId) => UiRole::Edit,
        t if t == id(UIA_DocumentControlTypeId) => UiRole::Document,
        t if t == id(UIA_TextControlTypeId) => UiRole::Text,
        t if t == id(UIA_ComboBoxControlTypeId) => UiRole::ComboBox,
        t if t == id(UIA_TreeItemControlTypeId) => UiRole::TreeItem,
        t if t == id(UIA_SliderControlTypeId) => UiRole::Slider,
        t if t == id(UIA_SpinnerControlTypeId) => UiRole::Spinner,
        t if t == id(UIA_WindowControlTypeId) => UiRole::Window,
        t if t == id(UIA_PaneControlTypeId) => UiRole::Pane,
        other => UiRole::Other(other),
    }
}

unsafe fn read_element(
    element: &IUIAutomationElement,
    expected_pid: u32,
) -> Result<Option<UiElement>, ObservationIssue> {
    unsafe {
        if element
            .CurrentIsPassword()
            .map_err(|_| ObservationIssue::Unknown)?
            .as_bool()
        {
            return Err(ObservationIssue::ProtectedSurface);
        }
        if element
            .CurrentProcessId()
            .map_err(|_| ObservationIssue::Unknown)? as u32
            != expected_pid
        {
            return Ok(None);
        }
        let name: String = element
            .CurrentName()
            .map_err(|_| ObservationIssue::Unknown)?
            .to_string()
            .chars()
            .take(512)
            .collect();
        let control_type = element
            .CurrentControlType()
            .map_err(|_| ObservationIssue::Unknown)?
            .0 as u32;
        let bounds = pixels(
            element
                .CurrentBoundingRectangle()
                .map_err(|_| ObservationIssue::Unknown)?,
        );
        let enabled = element
            .CurrentIsEnabled()
            .map_err(|_| ObservationIssue::Unknown)?
            .as_bool();
        let offscreen = element
            .CurrentIsOffscreen()
            .map_err(|_| ObservationIssue::Unknown)?
            .as_bool();
        let focused = element
            .CurrentHasKeyboardFocus()
            .map_err(|_| ObservationIssue::Unknown)?
            .as_bool();
        let mut patterns = UiPatternSet::empty();
        if element
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::INVOKE;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::SELECTION_ITEM;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::SELECTION;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::TOGGLE;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::EXPAND_COLLAPSE;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::VALUE;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::SCROLL;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::SCROLL_ITEM;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::TEXT;
        }
        if element
            .GetCurrentPatternAs::<IUIAutomationWindowPattern>(UIA_WindowPatternId)
            .is_ok()
        {
            patterns = patterns | UiPatternSet::WINDOW;
        }
        let selected = if patterns.contains(UiPatternSet::SELECTION_ITEM) {
            element
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .ok()
                .and_then(|pattern| pattern.CurrentIsSelected().ok())
                .map(|value| value.as_bool())
        } else {
            None
        };
        let toggled = if patterns.contains(UiPatternSet::TOGGLE) {
            element
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()
                .and_then(|pattern| pattern.CurrentToggleState().ok())
                .and_then(|state| {
                    if state == ToggleState_On {
                        Some(true)
                    } else if state == ToggleState_Off {
                        Some(false)
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        let expanded = if patterns.contains(UiPatternSet::EXPAND_COLLAPSE) {
            element
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .ok()
                .and_then(|pattern| pattern.CurrentExpandCollapseState().ok())
                .and_then(|state| {
                    if state == ExpandCollapseState_Expanded {
                        Some(true)
                    } else if state == ExpandCollapseState_Collapsed
                        || state == ExpandCollapseState_PartiallyExpanded
                    {
                        Some(false)
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        Ok(Some(UiElement {
            role: role_from_control_type(control_type),
            name,
            bounds,
            enabled,
            offscreen,
            focused,
            password: false,
            selected,
            toggled,
            expanded,
            patterns,
        }))
    }
}

/// Enumerates a bounded, password-safe UIA tree for one verified window.
///
/// Returns [`ObservationIssue::ProtectedSurface`] as soon as any element
/// reports a password role. Elements belonging to other processes are skipped
/// rather than read. Traversal stops at [`MAX_UI_ELEMENTS`] or
/// [`MAX_UI_DEPTH`] and reports `truncated = true`.
pub fn observe_ui_tree(
    facts: &WindowFacts,
    stop: &StopToken,
    max_elements: usize,
) -> Result<UiObservation, ObservationIssue> {
    let limit = max_elements.clamp(1, MAX_UI_ELEMENTS);
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    let automation = crate::desktop::settings::Automation::new()
        .map_err(|_| ObservationIssue::Unsupported)?
        .0;
    unsafe {
        let root = automation
            .ElementFromHandle(handle(facts.identity.window))
            .map_err(|_| ObservationIssue::Unsupported)?;
        let walker = automation
            .ControlViewWalker()
            .map_err(|_| ObservationIssue::Unsupported)?;
        let mut elements = Vec::new();
        let mut truncated = false;
        let mut stack: Vec<(IUIAutomationElement, usize)> = vec![(root, 0)];
        while let Some((element, depth)) = stack.pop() {
            if stop.cancelled() {
                return Err(ObservationIssue::ScopeRevoked);
            }
            if elements.len() >= limit {
                truncated = true;
                break;
            }
            if let Some(item) = read_element(&element, facts.identity.pid)? {
                elements.push(item);
            }
            if depth >= MAX_UI_DEPTH {
                truncated = true;
                continue;
            }
            let mut children = Vec::new();
            let mut child = match walker.GetFirstChildElement(&element) {
                Ok(child) => child,
                Err(_) => continue,
            };
            loop {
                if children.len() >= limit {
                    truncated = true;
                    break;
                }
                children.push(child.clone());
                match walker.GetNextSiblingElement(&child) {
                    Ok(next) => child = next,
                    Err(_) => break,
                }
            }
            for child in children.into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
        Ok(UiObservation {
            elements,
            truncated,
        })
    }
}

unsafe fn bitblt_frame(bounds: Rect) -> Result<ScreenFrame, ObservationIssue> {
    let width = i32::try_from(bounds.width).map_err(|_| ObservationIssue::Unsupported)?;
    let height = i32::try_from(bounds.height).map_err(|_| ObservationIssue::Unsupported)?;
    unsafe {
        let screen = GetDC(None);
        if screen.0.is_null() {
            return Err(ObservationIssue::Unknown);
        }
        let dc = CreateCompatibleDC(Some(screen));
        if dc.0.is_null() {
            let _ = ReleaseDC(None, screen);
            return Err(ObservationIssue::Unknown);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pointer = std::ptr::null_mut();
        let result = (|| -> Result<ScreenFrame, ObservationIssue> {
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pointer, None, 0)
                .map_err(|_| ObservationIssue::Unknown)?;
            if pointer.is_null() {
                let _ = DeleteObject(bitmap.into());
                return Err(ObservationIssue::Unknown);
            }
            let old = SelectObject(dc, bitmap.into());
            let copied = !old.0.is_null()
                && BitBlt(
                    dc,
                    0,
                    0,
                    width,
                    height,
                    Some(screen),
                    bounds.x,
                    bounds.y,
                    SRCCOPY,
                )
                .is_ok()
                && GdiFlush().as_bool();
            let bytes = if copied {
                std::slice::from_raw_parts(
                    pointer.cast::<u8>(),
                    (bounds.width * bounds.height * 4) as usize,
                )
                .to_vec()
            } else {
                Vec::new()
            };
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            if bytes.is_empty() {
                return Err(ObservationIssue::BlankCapture);
            }
            Ok(ScreenFrame {
                width: bounds.width,
                height: bounds.height,
                media_type: "image/bgra".into(),
                bytes,
            })
        })();
        let _ = DeleteDC(dc);
        let _ = ReleaseDC(None, screen);
        result
    }
}

/// Captures one virtual-screen physical-pixel rectangle from the ordinary
/// desktop into memory. The rectangle must lie on an active display; blank,
/// protected-desktop, or failed captures return an explicit issue.
pub fn capture_desktop_rect(
    bounds: Rect,
    stop: &StopToken,
) -> Result<ScreenFrame, ObservationIssue> {
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    if bounds.is_empty()
        || bounds.width > MAX_CAPTURE_DIMENSION
        || bounds.height > MAX_CAPTURE_DIMENSION
        || bounds.width.saturating_mul(bounds.height) > MAX_CAPTURE_PIXELS
    {
        return Err(ObservationIssue::Unsupported);
    }
    desktop_is_default()?;
    let frame = unsafe { bitblt_frame(bounds)? };
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    validate_frame(&frame, bounds)?;
    Ok(frame)
}

/// Maps a typed observation issue to the explicit non-observed outcome.
///
/// Protected/revoked/denied reasons become [ObservationOutcome::Denied],
/// unsupported becomes [ObservationOutcome::Unsupported], and every other
/// trust failure stays [ObservationOutcome::Unknown]. None of these outcomes
/// carries a record or inferred pixels.
pub fn outcome_for_issue(issue: ObservationIssue) -> ObservationOutcome {
    match issue {
        ObservationIssue::ProtectedSurface
        | ObservationIssue::ScopeRevoked
        | ObservationIssue::Denied => ObservationOutcome::Denied(issue),
        ObservationIssue::Unsupported => ObservationOutcome::Unsupported(issue),
        _ => ObservationOutcome::Unknown(issue),
    }
}

/// Stateful observer issuing monotonic revisions and timestamps.
pub struct DesktopObserver {
    stop: StopToken,
    clock: ObservationClock,
    revision: u64,
    max_elements: usize,
}

impl DesktopObserver {
    /// Creates an observer for one job/session lifetime.
    pub fn new(stop: StopToken) -> Self {
        Self {
            stop,
            clock: ObservationClock::new(),
            revision: 0,
            max_elements: MAX_UI_ELEMENTS,
        }
    }

    fn next_revision(&mut self) -> ObservationRevision {
        self.revision = self.revision.saturating_add(1);
        ObservationRevision(self.revision)
    }

    /// Observes one target, returning explicit unsupported/unknown/denied
    /// statuses instead of fabricating data.
    pub fn observe(
        &mut self,
        target: &CaptureTarget,
        channels: ObservationChannels,
    ) -> ObservationOutcome {
        if self.stop.cancelled() {
            return ObservationOutcome::Denied(ObservationIssue::ScopeRevoked);
        }
        match *target {
            CaptureTarget::Window(window) => self.observe_window(window, channels),
            CaptureTarget::Region { display, bounds } => {
                self.observe_region(display, bounds, true, channels)
            }
            CaptureTarget::Display(display) => {
                let Some(info) = layout()
                    .ok()
                    .and_then(|topology| topology.display(display).cloned())
                else {
                    return ObservationOutcome::Unknown(ObservationIssue::Unknown);
                };
                self.observe_region(
                    display,
                    Rect::new(0, 0, info.bounds.width, info.bounds.height),
                    false,
                    channels,
                )
            }
        }
    }

    fn observe_window(
        &mut self,
        window: WindowId,
        channels: ObservationChannels,
    ) -> ObservationOutcome {
        let facts = match inspect_window(window, &self.stop) {
            Ok(facts) => facts,
            Err(issue) => return outcome_for_issue(issue),
        };
        let pixels_state = if channels.pixels {
            match super::capture_window_frame(window, &self.stop) {
                Ok(frame) => ChannelState::Observed(ScopedPixels {
                    frame,
                    bounds: facts.bounds,
                }),
                Err(ObservationIssue::Unsupported) => {
                    ChannelState::Unsupported(ObservationIssue::Unsupported)
                }
                Err(issue) => ChannelState::Unavailable(issue),
            }
        } else {
            ChannelState::NotRequested
        };
        let ui_state = if channels.ui {
            match observe_ui_tree(&facts, &self.stop, self.max_elements) {
                Ok(ui) => ChannelState::Observed(ui),
                Err(ObservationIssue::Unsupported) => {
                    ChannelState::Unsupported(ObservationIssue::Unsupported)
                }
                Err(issue) => ChannelState::Unavailable(issue),
            }
        } else {
            ChannelState::NotRequested
        };
        if !pixels_state.is_observed() && !ui_state.is_observed() {
            let issue = pixels_state
                .issue()
                .or_else(|| ui_state.issue())
                .unwrap_or(ObservationIssue::Unknown);
            return if issue == ObservationIssue::Unsupported {
                ObservationOutcome::Unsupported(issue)
            } else {
                ObservationOutcome::Unknown(issue)
            };
        }
        // The window must still be the same focused, correctly placed target.
        match inspect_window(window, &self.stop) {
            Ok(again) if again == facts => {}
            Ok(_) => return ObservationOutcome::Unknown(ObservationIssue::TargetChanged),
            Err(issue) => return ObservationOutcome::Unknown(issue),
        }
        if self.stop.cancelled() {
            return ObservationOutcome::Denied(ObservationIssue::ScopeRevoked);
        }
        let revision = self.next_revision();
        ObservationOutcome::Observed(Box::new(ObservationRecord {
            meta: ObservationMeta {
                revision,
                target: CaptureTarget::Window(window),
                topology_revision: facts.topology_revision,
                window: Some(facts.identity),
                monitor: Some(facts.monitor),
                bounds: facts.bounds,
                scale: Some(facts.scale),
                captured_at: self.clock.now(),
            },
            pixels: pixels_state,
            ui: ui_state,
        }))
    }

    fn observe_region(
        &mut self,
        display_id: DisplayId,
        local: Rect,
        is_region: bool,
        channels: ObservationChannels,
    ) -> ObservationOutcome {
        let Ok(topology) = layout() else {
            return ObservationOutcome::Unknown(ObservationIssue::TopologyChanged);
        };
        let Some(info) = topology.display(display_id).cloned() else {
            return ObservationOutcome::Unknown(ObservationIssue::OutsideApprovedScope);
        };
        let local_display = Rect::new(0, 0, info.bounds.width, info.bounds.height);
        if local.is_empty() || !local_display.contains_rect(local) {
            return ObservationOutcome::Denied(ObservationIssue::OutsideApprovedScope);
        }
        let Some(virtual_bounds) = info.local_rect_to_virtual(local) else {
            return ObservationOutcome::Unknown(ObservationIssue::GeometryMismatch);
        };
        let pixels_state = if channels.pixels {
            match capture_desktop_rect(virtual_bounds, &self.stop) {
                Ok(frame) => ChannelState::Observed(ScopedPixels {
                    frame,
                    bounds: virtual_bounds,
                }),
                Err(ObservationIssue::Unsupported) => {
                    ChannelState::Unsupported(ObservationIssue::Unsupported)
                }
                Err(issue) => ChannelState::Unavailable(issue),
            }
        } else {
            ChannelState::NotRequested
        };
        let ui_state = if channels.ui {
            ChannelState::Unsupported(ObservationIssue::Unsupported)
        } else {
            ChannelState::NotRequested
        };
        if !pixels_state.is_observed() && !ui_state.is_observed() {
            let issue = pixels_state.issue().unwrap_or(ObservationIssue::Unknown);
            return if issue == ObservationIssue::Unsupported {
                ObservationOutcome::Unsupported(issue)
            } else {
                ObservationOutcome::Unknown(issue)
            };
        }
        // Topology must not have changed during the capture.
        match layout() {
            Ok(again) if again.revision() == topology.revision() => {}
            _ => return ObservationOutcome::Unknown(ObservationIssue::TopologyChanged),
        }
        if self.stop.cancelled() {
            return ObservationOutcome::Denied(ObservationIssue::ScopeRevoked);
        }
        let target = if is_region {
            CaptureTarget::Region {
                display: display_id,
                bounds: local,
            }
        } else {
            CaptureTarget::Display(display_id)
        };
        let revision = self.next_revision();
        ObservationOutcome::Observed(Box::new(ObservationRecord {
            meta: ObservationMeta {
                revision,
                target,
                topology_revision: topology.revision(),
                window: None,
                monitor: Some(display_id),
                bounds: virtual_bounds,
                scale: Some(info.scale),
                captured_at: self.clock.now(),
            },
            pixels: pixels_state,
            ui: ui_state,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_type_mapping_covers_common_roles_and_preserves_unknown_ids() {
        assert_eq!(
            role_from_control_type(UIA_ButtonControlTypeId.0 as u32),
            UiRole::Button
        );
        assert_eq!(
            role_from_control_type(UIA_CheckBoxControlTypeId.0 as u32),
            UiRole::CheckBox
        );
        assert_eq!(
            role_from_control_type(UIA_RadioButtonControlTypeId.0 as u32),
            UiRole::RadioButton
        );
        assert_eq!(
            role_from_control_type(UIA_TabItemControlTypeId.0 as u32),
            UiRole::TabItem
        );
        assert_eq!(
            role_from_control_type(UIA_ListItemControlTypeId.0 as u32),
            UiRole::ListItem
        );
        assert_eq!(
            role_from_control_type(UIA_MenuItemControlTypeId.0 as u32),
            UiRole::MenuItem
        );
        assert_eq!(
            role_from_control_type(UIA_HyperlinkControlTypeId.0 as u32),
            UiRole::Hyperlink
        );
        assert_eq!(
            role_from_control_type(UIA_EditControlTypeId.0 as u32),
            UiRole::Edit
        );
        assert_eq!(
            role_from_control_type(UIA_DocumentControlTypeId.0 as u32),
            UiRole::Document
        );
        assert_eq!(
            role_from_control_type(UIA_TextControlTypeId.0 as u32),
            UiRole::Text
        );
        assert_eq!(
            role_from_control_type(UIA_ComboBoxControlTypeId.0 as u32),
            UiRole::ComboBox
        );
        assert_eq!(
            role_from_control_type(UIA_TreeItemControlTypeId.0 as u32),
            UiRole::TreeItem
        );
        assert_eq!(
            role_from_control_type(UIA_SliderControlTypeId.0 as u32),
            UiRole::Slider
        );
        assert_eq!(
            role_from_control_type(UIA_SpinnerControlTypeId.0 as u32),
            UiRole::Spinner
        );
        assert_eq!(
            role_from_control_type(UIA_WindowControlTypeId.0 as u32),
            UiRole::Window
        );
        assert_eq!(
            role_from_control_type(UIA_PaneControlTypeId.0 as u32),
            UiRole::Pane
        );
        assert_eq!(role_from_control_type(60000), UiRole::Other(60000));
        assert_eq!(role_from_control_type(0), UiRole::Other(0));
    }

    #[test]
    fn protected_app_filter_blocks_shells_terminals_and_credential_surfaces() {
        for path in [
            r"C:\Windows\System32\cmd.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\pwsh.exe",
            r"C:\Windows\System32\consent.exe",
            r"C:\Windows\System32\logonui.exe",
            r"C:\Windows\System32\regedit.exe",
            r"C:\Program Files\KeePass\KeePass.exe",
            r"C:\Users\test\AppData\Local\OrbitDesktop\orbit-desktop.exe",
        ] {
            assert!(protected_application(path), "{path}");
        }
        for path in [
            r"C:\Windows\System32\notepad.exe",
            r"C:\Windows\explorer.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe",
        ] {
            assert!(!protected_application(path), "{path}");
        }
    }

    #[test]
    fn denied_protected_and_ambiguous_observations_never_carry_records() {
        let denied = outcome_for_issue(ObservationIssue::ProtectedSurface);
        assert!(matches!(
            denied,
            ObservationOutcome::Denied(ObservationIssue::ProtectedSurface)
        ));
        assert!(denied.record().is_none() && !denied.is_observed());
        assert!(matches!(
            outcome_for_issue(ObservationIssue::ScopeRevoked),
            ObservationOutcome::Denied(ObservationIssue::ScopeRevoked)
        ));
        assert!(matches!(
            outcome_for_issue(ObservationIssue::Unsupported),
            ObservationOutcome::Unsupported(ObservationIssue::Unsupported)
        ));
        for issue in [
            ObservationIssue::FocusLost,
            ObservationIssue::BlankCapture,
            ObservationIssue::Occluded,
            ObservationIssue::AmbiguousTopology,
            ObservationIssue::IdentityReused,
            ObservationIssue::TopologyChanged,
        ] {
            let outcome = outcome_for_issue(issue);
            assert!(matches!(outcome, ObservationOutcome::Unknown(_)));
            assert!(outcome.record().is_none());
            assert_eq!(outcome.issue(), Some(issue));
        }
    }

    #[test]
    fn channel_request_constants_and_caps_are_bounded() {
        assert_eq!(
            ObservationChannels::PIXELS,
            ObservationChannels {
                pixels: true,
                ui: false
            }
        );
        assert_eq!(
            ObservationChannels::UI,
            ObservationChannels {
                pixels: false,
                ui: true
            }
        );
        assert_eq!(
            ObservationChannels::BOTH,
            ObservationChannels {
                pixels: true,
                ui: true
            }
        );
        assert_eq!(MAX_CAPTURE_DIMENSION, 8192);
        assert_eq!(MAX_CAPTURE_PIXELS, 20_000_000);
        assert_eq!(MAX_UI_ELEMENTS, 512);
        assert_eq!(MAX_UI_DEPTH, 24);
    }
}
