//! Only one UIA operation may write to Settings: invoke the Display navigation
//! row. No SetValue, Select, Expand, keyboard injection, or desktop clicks.
use super::{native::*, Fallible};
use orbit_desktop::{input::*, job::JobId, runtime::*, screen::*};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    core::{BOOL, HSTRING, PWSTR},
    Foundation::Uri,
    System::Launcher,
    Win32::{
        Foundation::*,
        System::{Com::*, SystemInformation::GetSystemWindowsDirectoryW, Threading::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

const UNAVAILABLE: &str =
    "Cannot confirm Settings control. Keep System > Display visible and run again.";
const CHANGED: &str = "Settings, focus or screen changed. Discarded stale observation. Run again.";

fn executable(pid: u32, relative: &str) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut n,
        )
        .is_ok();
        let _ = CloseHandle(process);
        let mut sys = [0u16; 512];
        let len = GetSystemWindowsDirectoryW(Some(&mut sys)) as usize;
        ok && len > 0
            && len < sys.len()
            && String::from_utf16_lossy(&buf[..n as usize]).eq_ignore_ascii_case(&format!(
                "{}\\{}",
                String::from_utf16_lossy(&sys[..len]),
                relative
            ))
    }
}
fn settings(pid: u32) -> bool {
    executable(pid, r"ImmersiveControlPanel\SystemSettings.exe")
}
unsafe extern "system" fn core_window(w: HWND, data: LPARAM) -> BOOL {
    let pid = owner(id(w));
    if settings(pid) && IsWindowVisible(w).as_bool() {
        let found = &mut *(data.0 as *mut Vec<(u32, WindowId)>);
        found.push((pid, id(w)));
    }
    BOOL(1)
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub window: WindowId,
    pub pid: u32,
    pub core: WindowId,
    pub rect: Rect,
    pub layout: DisplayTopology,
}
impl Target {
    pub fn identify() -> Fallible<Self> {
        let window = foreground();
        focused(window)?;
        Self::inspect(window)
    }
    fn inspect(window: WindowId) -> Fallible<Self> {
        let mut pid = owner(window);
        let mut core = window;
        if !settings(pid) {
            if !executable(pid, r"System32\ApplicationFrameHost.exe") {
                return Err("Expected Windows Settings in foreground");
            }
            let mut found = Vec::<(u32, WindowId)>::new();
            unsafe {
                let _ = EnumChildWindows(
                    Some(handle(window)),
                    Some(core_window),
                    LPARAM(&mut found as *mut _ as _),
                );
            }
            if found.len() != 1 {
                return Err("Cannot verify Settings host");
            }
            (pid, core) = found[0];
        }
        Ok(Self {
            window,
            pid,
            core,
            rect: bounds(window)?,
            layout: topology()?,
        })
    }
    // A keyboard or accessibility client can activate our approval dialog.
    // "Allow & return" may only restore the same verified Settings HWND.
    pub fn after_dialog(&self, orbit: WindowId, stop: &StopToken) -> Fallible<()> {
        stop.check()?;
        if foreground() == orbit {
            if Self::inspect(self.window)? != *self {
                return Err("Settings moved, resized or changed before approval. Run again.");
            }
            focused(orbit)?;
            stop.check()?;
            if !unsafe { SetForegroundWindow(handle(self.window)) }.as_bool() {
                return Err("Windows did not restore Settings focus.");
            }
            for _ in 0..20 {
                stop.check()?;
                let fg = foreground();
                if fg.0 != 0 && fg != orbit && fg != self.window {
                    return Err("Another window took focus during approval");
                }
                if self.check().is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        std::thread::sleep(Duration::from_millis(350));
        stop.check()?;
        self.check()
    }
    pub fn check(&self) -> Fallible<()> {
        let new = Self::identify()?;
        if new.core != self.core || new.window != self.window || new.pid != self.pid {
            return Err("Settings window identity changed");
        }
        if new.layout != self.layout {
            return Err("Active monitor or scaling changed");
        }
        if new.rect != self.rect {
            return Err("Settings moved or resized");
        }
        Ok(())
    }
}

pub fn launch(orbit: WindowId, stop: &StopToken) -> Fallible<Target> {
    let original = topology()?;
    focused(orbit)?;
    if owner(orbit) != unsafe { GetCurrentProcessId() } {
        return Err("Wrong launcher");
    }
    stop.check()?;
    let uri = Uri::CreateUri(&HSTRING::from("ms-settings:system"))
        .map_err(|_| "Settings URI unavailable")?;
    stop.check()?;
    let op = Launcher::LaunchUriAsync(&uri).map_err(|_| "Windows declined the Settings launch")?;
    while op.Status().is_ok_and(|status| status.0 == 0) {
        if stop.cancelled() {
            let _ = op.Cancel();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let activated = op.join();
    stop.check()?;
    if !activated.unwrap_or(false) {
        return Err("Windows could not open Settings");
    }
    for _ in 0..80 {
        stop.check()?;
        if let Ok(t) = Target::identify() {
            if t.layout != original {
                return Err(CHANGED);
            }
            std::thread::sleep(Duration::from_millis(350));
            if t.check().is_ok() {
                return Ok(t);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Settings did not become the focused target. Run again.")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    System,
    Display,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    pub area: Rect,
    pub value: Option<(u32, u32)>,
}
impl Row {
    pub fn click(&self) -> ActionProposal {
        ActionProposal(InputAction::Click {
            at: Point::new(
                self.area.x + (self.area.width / 2) as i32,
                self.area.y + (self.area.height / 2) as i32,
            ),
            button: MouseButton::Left,
        })
    }
}

fn resolution(text: &str) -> Option<(u32, u32)> {
    let (a, b) = text.trim().split_once(['×', 'x'])?;
    let b = b.split_once('(').map_or(b, |(n, _)| n);
    let number = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (100..=65535).contains(n))
    };
    Some((number(a)?, number(b)?))
}

pub struct Automation(pub IUIAutomation);
impl Automation {
    pub fn new() -> Fallible<Self> {
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map(Self)
            .map_err(|_| UNAVAILABLE)
    }
    unsafe fn find(
        &self,
        t: &Target,
        page: Page,
    ) -> windows::core::Result<Option<IUIAutomationElement>> {
        let root = self.0.ElementFromHandle(handle(t.core))?;
        let kind = match page {
            Page::System => UIA_ListItemControlTypeId,
            Page::Display => UIA_ComboBoxControlTypeId,
        };
        let predicate = self.0.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &windows::Win32::System::Variant::VARIANT::from(kind.0),
        )?;
        let list = root.FindAll(TreeScope_Descendants, &predicate)?;
        let mut found = None;
        for i in 0..list.Length()? {
            let item = list.GetElement(i)?;
            if item.CurrentControlType()? != kind {
                continue;
            }
            if item.CurrentProcessId()? as u32 != t.pid || item.CurrentIsOffscreen()?.as_bool() {
                continue;
            }
            let matches = match page {
                Page::System => {
                    item.CurrentClassName()? == "ListViewItem"
                        && matches!(
                            item.CurrentName()?.to_string().as_str(),
                            "Display" | "จอแสดงผล" | "การแสดงผล"
                        )
                }
                Page::Display => {
                    item.CurrentAutomationId()? == "SystemSettings_Display_Resolution_ComboBox"
                }
            };
            if matches {
                if found.is_some() {
                    return Ok(None);
                }
                found = Some(item);
            }
        }
        Ok(found)
    }
    pub fn read(&self, t: &Target, page: Page) -> Fallible<(Row, IUIAutomationElement)> {
        t.check()?;
        unsafe {
            let item = self
                .find(t, page)
                .map_err(|_| "UI Automation could not enumerate Settings")?
                .ok_or(match page {
                    Page::System => "Waiting for the System page and a unique Display row",
                    Page::Display => "Waiting for the Display resolution combo box",
                })?;
            let area = pixels(item.CurrentBoundingRectangle().map_err(|_| UNAVAILABLE)?);
            if area.is_empty()
                || !t.rect.contains_rect(area)
                || !t.layout.primary().bounds.contains_rect(area)
            {
                return Err(UNAVAILABLE);
            }
            let value = if page == Page::Display {
                let pattern: IUIAutomationSelectionPattern = item
                    .GetCurrentPatternAs(UIA_SelectionPatternId)
                    .map_err(|_| UNAVAILABLE)?;
                let selected = pattern.GetCurrentSelection().map_err(|_| UNAVAILABLE)?;
                if selected.Length().map_err(|_| UNAVAILABLE)? != 1 {
                    return Err("Ambiguous resolution");
                }
                let child = selected.GetElement(0).map_err(|_| UNAVAILABLE)?;
                if child
                    .CurrentIsOffscreen()
                    .map_err(|_| UNAVAILABLE)?
                    .as_bool()
                    || child.CurrentProcessId().map_err(|_| UNAVAILABLE)? as u32 != t.pid
                {
                    return Err(UNAVAILABLE);
                }
                Some(
                    resolution(&child.CurrentName().map_err(|_| UNAVAILABLE)?.to_string())
                        .ok_or("Unrecognized resolution")?,
                )
            } else {
                None
            };
            Ok((Row { area, value }, item))
        }
    }
}

// Extract only the control. The full window never reaches the provider.
pub fn crop(frame: &ScreenFrame, window: Rect, row: Rect) -> Fallible<ScreenFrame> {
    if !window.contains_rect(row)
        || row.is_empty()
        || (frame.width, frame.height) != (window.width, window.height)
        || frame.bytes.len() != window.width as usize * window.height as usize * 4
    {
        return Err(CHANGED);
    }
    let mut bytes = vec![];
    for y in 0..row.height {
        let start = (((row.y - window.y) as u32 + y) * window.width + (row.x - window.x) as u32)
            as usize
            * 4;
        bytes.extend_from_slice(&frame.bytes[start..start + row.width as usize * 4]);
    }
    if bytes
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[..3] == bytes[..3])
    {
        return Err("Blank Settings control capture");
    }
    Ok(ScreenFrame {
        width: row.width,
        height: row.height,
        media_type: "image/bgra".into(),
        bytes,
    })
}

pub struct Snapshot {
    pub page: Page,
    pub target: Target,
    pub row: Row,
    pub image: ScreenFrame,
    pub when: Instant,
}
impl Snapshot {
    pub fn compare(&self, row: &Row, image: &ScreenFrame) -> Fallible<()> {
        if self.when.elapsed() > Duration::from_secs(90) {
            return Err("Preview expired. Run again.");
        }
        if self.row != *row {
            return Err("Control changed. Run again.");
        }
        if self.image != *image {
            return Err("Control pixels changed. Discarded stale screenshot. Run again.");
        }
        Ok(())
    }
}
pub type Evidence = Rc<RefCell<Option<Snapshot>>>;
pub struct Windows {
    pub api: Rc<Automation>,
    pub evidence: Evidence,
    pub stop: StopToken,
    pub revision: u64,
}
impl Windows {
    fn verify(&self, a: &InputAction) -> Fallible<IUIAutomationElement> {
        self.stop.check()?;
        let slot = self.evidence.borrow();
        let s = slot.as_ref().ok_or(CHANGED)?;
        if s.page != Page::System || *a != s.row.click().0 {
            return Err("Outside Display navigation scope");
        }
        let (row, item) = self.api.read(&s.target, Page::System)?;
        let obs = Capture(self.stop.clone()).observe(&CaptureTarget::Window(s.target.window))?;
        s.compare(&row, &crop(&obs.frame, s.target.rect, row.area)?)?;
        s.target.check()?;
        if let InputAction::Click { at, .. } = a {
            let hit = unsafe { GetAncestor(WindowFromPoint(POINT { x: at.x, y: at.y }), GA_ROOT) };
            if id(hit) != s.target.window {
                return Err("Display row is covered. Move Orbit aside and retry.");
            }
        }
        self.stop.check()?;
        Ok(item)
    }
}
impl ActionGuard for Windows {
    type Error = &'static str;
    fn observe_action(
        &mut self,
        job_id: JobId,
        p: &ActionProposal,
        _: ActionCheckpoint,
        _: Option<&ActionEvidence>,
    ) -> Fallible<ActionObservation> {
        self.verify(&p.0)?;
        self.revision += 1;
        let slot = self.evidence.borrow();
        let s = slot.as_ref().ok_or(CHANGED)?;
        // Compare actual observations in verify. Fingerprints identify the
        // exact scope to the ledger and UI, never substitute for equality.
        use std::hash::{DefaultHasher, Hash, Hasher};
        let fingerprint = |value: &dyn Fn(&mut DefaultHasher)| {
            let mut hash = DefaultHasher::new();
            value(&mut hash);
            hash.finish()
        };
        let topology_revision = fingerprint(&|h| {
            for display in s.target.layout.displays() {
                (
                    display.id,
                    display.bounds,
                    display.work_area,
                    display.scale,
                    display.is_primary,
                )
                    .hash(h);
            }
        });
        let target_revision = fingerprint(&|h| {
            (
                s.target.pid,
                s.target.core,
                s.target.rect,
                s.row.area,
                &s.image.bytes,
            )
                .hash(h)
        });
        Ok(ActionObservation::Evidence(ActionEvidence {
            job_id,
            proposal: p.clone(),
            revision: self.revision,
            target: ActionTarget {
                window: s.target.window,
                display: s.target.layout.primary().id,
            },
            topology_revision,
            target_revision,
            focus: FocusObservation::Focused,
        }))
    }
}
impl InputController for Windows {
    type Error = &'static str;
    fn execute(&mut self, a: &InputAction) -> Fallible<()> {
        let item = self.verify(a)?;
        unsafe {
            let invoke: IUIAutomationInvokePattern = item
                .GetCurrentPatternAs(UIA_InvokePatternId)
                .map_err(|_| UNAVAILABLE)?;
            if !item.CurrentIsEnabled().map_err(|_| UNAVAILABLE)?.as_bool() {
                return Err(UNAVAILABLE);
            }
            let slot = self.evidence.borrow();
            let s = slot.as_ref().ok_or(CHANGED)?;
            s.target.check()?;
            if pixels(item.CurrentBoundingRectangle().map_err(|_| UNAVAILABLE)?) != s.row.area {
                return Err(CHANGED);
            }
            self.stop.check()?;
            invoke
                .Invoke()
                .map_err(|_| "Navigation dispatch unconfirmed")
        }
    }
    // UI Automation Invoke has no down/up state.
    fn release_all(&mut self) -> Fallible<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_parse_selected_dimensions() {
        assert_eq!(resolution("2560 × 1440 (Recommended)"), Some((2560, 1440)));
        assert_eq!(resolution("1920 x 1080"), Some((1920, 1080)));
        assert_eq!(resolution("set 1920 × 1080"), None);
        assert_eq!(resolution("1920 × 1080 then click"), None);
    }
    #[test]
    fn mirrored_or_multiple_displays_are_ambiguous() {
        assert!(single(2, 2).is_err());
        assert!(single(1, 2).is_err());
        assert!(single(1, 1).is_ok());
    }

    #[test]
    fn stale_or_modified_pixels_fail_closed() {
        let display = DisplayInfo {
            id: DisplayId(1),
            bounds: Rect::new(0, 0, 600, 400),
            work_area: Rect::new(0, 0, 600, 400),
            is_primary: true,
            scale: DisplayScale::default(),
        };
        let t = Target {
            window: WindowId(2),
            core: WindowId(3),
            pid: 88,
            rect: display.bounds,
            layout: DisplayTopology::new(vec![display]).unwrap(),
        };
        let row = Row {
            area: Rect::new(0, 0, 2, 1),
            value: None,
        };
        let mut image = ScreenFrame {
            width: 2,
            height: 1,
            media_type: "image/bgra".into(),
            bytes: vec![0, 0, 0, 0, 50, 50, 50, 0],
        };
        let mut s = Snapshot {
            page: Page::System,
            target: t,
            row: row.clone(),
            image: image.clone(),
            when: Instant::now(),
        };
        assert!(s.compare(&row, &image).is_ok());
        image.bytes[0] = 2;
        assert!(s.compare(&row, &image).is_err());
        s.when = Instant::now() - Duration::from_secs(91);
        assert!(s.compare(&row, &s.image).is_err());
    }
    #[test]
    fn clip_to_exact_control_at_negative_origin() {
        let f = ScreenFrame {
            width: 3,
            height: 2,
            media_type: "image/bgra".into(),
            bytes: (0..24).collect(),
        };
        let w = Rect::new(-8, -8, 3, 2);
        assert_eq!(
            crop(&f, w, Rect::new(-7, -7, 2, 1)).unwrap().bytes,
            (16..24).collect::<Vec<_>>()
        );
        assert!(crop(&f, w, Rect::new(-7, -7, 3, 1)).is_err());
    }
}
