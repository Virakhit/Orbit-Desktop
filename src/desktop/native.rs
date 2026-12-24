//! Win32 handles never cross threads as Rust pointers. Revalidate both
//! the owning process and the window before using an observed HWND.
//!
//! v2 additive submodules live beneath this owned namespace:
//! * `native::observe` - verified identity/geometry/UIA/scoped pixels.
//! * `native::actions` - scoped UIA actions with semantic effect checks.
#[allow(dead_code)]
pub mod actions;
#[allow(dead_code)]
pub mod observe;
use super::Fallible;
use orbit_desktop::input::*;
use orbit_desktop::{runtime::StopToken, screen::*};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::{
    core::BOOL,
    Win32::{
        Devices::Display::*,
        Foundation::*,
        Graphics::Gdi::*,
        Storage::Xps::*,
        System::StationsAndDesktops::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

/// Low-integrity output directories can produce a process that cannot
/// communicate with Settings. Reject that environment and elevation alike.
pub fn standard_user() -> Fallible<()> {
    process_integrity(unsafe { windows::Win32::System::Threading::GetCurrentProcess() })
}
pub fn process_integrity(process: HANDLE) -> Fallible<()> {
    use windows::Win32::{Security::*, System::Threading::OpenProcessToken};
    const ERR: &str = "Cannot verify Windows process integrity";
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).map_err(|_| ERR)?;
        let mut buffer = [0usize; 64];
        let mut required = 0;
        let read = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut required,
        );
        let _ = CloseHandle(token);
        read.map_err(|_| ERR)?;
        // Windows returned a TOKEN_MANDATORY_LABEL with a SID in this buffer.
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        if !IsValidSid(sid).as_bool() {
            return Err(ERR);
        }
        let n = *GetSidSubAuthorityCount(sid);
        if n == 0 {
            return Err(ERR);
        }
        match *GetSidSubAuthority(sid,n as u32-1){
            0..8192=>Err("Low integrity process. Use the standard-user build in LocalAppData. Windows blocked access to Settings."),
            8192..12288=>Ok(()),
            _=>Err("Elevated process. Relaunch as a standard user."),
        }
    }
}

pub fn id(w: HWND) -> WindowId {
    WindowId(w.0 as u64)
}
pub fn handle(w: WindowId) -> HWND {
    HWND(w.0 as _)
}
pub fn foreground() -> WindowId {
    unsafe { id(GetForegroundWindow()) }
}
pub fn owner(w: WindowId) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(handle(w), Some(&mut pid));
    }
    pid
}

pub fn pixels(r: RECT) -> Rect {
    Rect::new(
        r.left,
        r.top,
        r.right.saturating_sub(r.left).max(0) as u32,
        r.bottom.saturating_sub(r.top).max(0) as u32,
    )
}
pub fn bounds(w: WindowId) -> Fallible<Rect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(handle(w), &mut rect) }.map_err(|_| "Cannot locate window")?;
    let r = pixels(rect);
    if r.is_empty() {
        return Err("Empty window");
    }
    Ok(r)
}
unsafe extern "system" fn monitor(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut x, mut y) = (0, 0);
    if !GetMonitorInfoW(h, &mut m).as_bool()
        || GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_err()
        || x != y
    {
        return BOOL(0);
    }
    let Some(scale) = DisplayScale::from_dpi(x) else {
        return BOOL(0);
    };
    // EnumDisplayMonitors invokes this callback synchronously.
    let list = &mut *(data.0 as *mut Vec<DisplayInfo>);
    list.push(DisplayInfo {
        id: DisplayId(h.0 as u64),
        bounds: pixels(m.rcMonitor),
        work_area: pixels(m.rcWork),
        scale,
        is_primary: m.dwFlags & 1 != 0,
    });
    BOOL(1)
}
pub struct Monitors;
impl DisplayProvider for Monitors {
    type Error = &'static str;
    fn display_topology(&mut self) -> Fallible<DisplayTopology> {
        let mut list = Vec::<DisplayInfo>::new();
        if !unsafe {
            EnumDisplayMonitors(None, None, Some(monitor), LPARAM(&mut list as *mut _ as _))
        }
        .as_bool()
        {
            return Err("Cannot verify monitor DPI");
        }
        DisplayTopology::new(list).map_err(|_| "Unsupported or uncertain monitor layout")
    }
}
pub fn single(count: usize, paths: u32) -> Fallible<()> {
    if count != 1 || paths != 1 {
        return Err("Which monitor? Multiple or mirrored displays cannot be matched safely in this build. No resolution reported.");
    }
    Ok(())
}
pub fn topology() -> Fallible<DisplayTopology> {
    let t = layout()?;
    single(t.displays().len(), t.displays().len() as u32)?;
    Ok(t)
}
pub fn layout() -> Fallible<DisplayTopology> {
    let t = Monitors.display_topology()?;
    let (mut n, mut m) = (0, 0);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m) != ERROR_SUCCESS
            || n > 256
            || m > 1024
        {
            return Err("Cannot identify active display paths");
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return Err("Monitor configuration changed");
        }
    }
    if n as usize != t.displays().len() {
        return Err("Mirrored or unknown display mapping");
    }
    Ok(t)
}

/// Typed focus and secure-desktop check used by observation and action
/// adapters. Requires the default input desktop, the approved window in the
/// foreground, and focus on a visible non-minimized descendant of that window.
pub fn focus_issue(w: WindowId) -> Result<(), ObservationIssue> {
    unsafe {
        let desk = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .map_err(|_| ObservationIssue::ProtectedSurface)?;
        let mut name = [0u16; 64];
        let read = GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            128,
            None,
        );
        let _ = CloseDesktop(desk);
        if read.is_err()
            || !String::from_utf16_lossy(&name)
                .trim_end_matches(char::from(0))
                .eq_ignore_ascii_case("Default")
        {
            return Err(ObservationIssue::ProtectedSurface);
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut info).is_err()
            || foreground() != w
            || info.hwndActive != handle(w)
            || info.hwndFocus.0.is_null()
            || GetAncestor(info.hwndFocus, GA_ROOT) != handle(w)
            || !IsWindowVisible(handle(w)).as_bool()
            || IsIconic(handle(w)).as_bool()
        {
            return Err(ObservationIssue::FocusLost);
        }
    }
    Ok(())
}

pub fn focused(w: WindowId) -> Fallible<()> {
    focus_issue(w).map_err(issue_message)
}

/// Non-sensitive human-readable message for an observation issue code.
pub fn issue_message(issue: ObservationIssue) -> &'static str {
    match issue {
        ObservationIssue::ProtectedSurface => {
            "Protected, elevated or unknown window. Take over manually, then start a new command."
        }
        ObservationIssue::FocusLost => "Focus changed. No further input. Run again when ready.",
        ObservationIssue::BlankCapture => "Window changed or capture was blank",
        ObservationIssue::Unsupported => "Window too large or unsupported",
        ObservationIssue::ScopeRevoked => "Stop requested",
        ObservationIssue::TargetChanged => "Window changed",
        ObservationIssue::Occluded => "Target is covered",
        ObservationIssue::OutsideApprovedScope => "Outside approved window or display",
        ObservationIssue::TopologyChanged | ObservationIssue::AmbiguousTopology => {
            "Monitor configuration changed or ambiguous"
        }
        _ => "Capture unavailable",
    }
}

pub struct Capture(pub StopToken);

/// Captures only the requested HWND into a top-down 32-bit BGRA frame and
/// returns typed issues for focus loss, protected surfaces, blank output, or
/// geometry/identity change. Never falls back to desktop BitBlt.
pub fn capture_window_frame(
    w: WindowId,
    stop: &StopToken,
) -> Result<ScreenFrame, ObservationIssue> {
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    let pid = owner(w);
    if pid == 0 {
        return Err(ObservationIssue::TargetChanged);
    }
    let rect = bounds(w).map_err(|_| ObservationIssue::TargetChanged)?;
    focus_issue(w)?;
    let (width, height) = (rect.width, rect.height);
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || width.saturating_mul(height) > 20_000_000
    {
        return Err(ObservationIssue::Unsupported);
    }
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    // Render only the requested HWND. Never fall back to desktop BitBlt.
    let mut bytes = unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.0.is_null() {
            return Err(ObservationIssue::Unknown);
        }
        let mut ptr = std::ptr::null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut ptr, None, 0)
        else {
            let _ = DeleteDC(dc);
            return Err(ObservationIssue::Unknown);
        };
        if !ptr.is_null() {
            std::ptr::write_bytes(ptr.cast::<u8>(), 0, width as usize * height as usize * 4);
        }
        let old = SelectObject(dc, bitmap.into());
        let mut result = Vec::new();
        if !old.0.is_null()
            && !ptr.is_null()
            && owner(w) == pid
            && foreground() == w
            && !stop.cancelled()
            && PrintWindow(handle(w), dc, PRINT_WINDOW_FLAGS(2)).as_bool()
            && GdiFlush().as_bool()
        {
            result =
                std::slice::from_raw_parts(ptr.cast::<u8>(), width as usize * height as usize * 4)
                    .to_vec();
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result
    };
    if stop.cancelled() {
        return Err(ObservationIssue::ScopeRevoked);
    }
    focus_issue(w)?;
    if owner(w) != pid || bounds(w).map_err(|_| ObservationIssue::TargetChanged)? != rect {
        return Err(ObservationIssue::TargetChanged);
    }
    if bytes.is_empty()
        || bytes
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[..3] == bytes[..3])
    {
        return Err(ObservationIssue::BlankCapture);
    }
    // BI_RGB 32-bit DIBs provide BGRX. The fourth byte is reserved,
    // not frame data. Normalize before any comparison or redaction so
    // a black source pixel cannot be mistaken for an explicit mask.
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Ok(ScreenFrame {
        width,
        height,
        media_type: "image/bgra".into(),
        bytes,
    })
}

impl ScreenObserver for Capture {
    type Error = &'static str;
    fn observe(&mut self, target: &CaptureTarget) -> Fallible<ScreenObservation> {
        let CaptureTarget::Window(w) = *target else {
            return Err("Only window capture is supported");
        };
        match capture_window_frame(w, &self.0) {
            Ok(frame) => Ok(ScreenObservation {
                target: *target,
                frame,
            }),
            Err(issue) => Err(issue_message(issue)),
        }
    }
}

// A bounded mouse/keyboard adapter for standard controls owned by Orbit.
// Never broadcasts keystrokes to the foreground queue.
pub struct ButtonInput {
    pub root: WindowId,
    pub button: WindowId,
    pub stop: StopToken,
    pub held: Option<u32>,
}
impl ButtonInput {
    fn validate(&self) -> Fallible<Rect> {
        self.stop.check()?;
        focused(self.root)?;
        let b = handle(self.button);
        unsafe {
            if owner(self.button) != GetCurrentProcessId()
                || GetAncestor(b, GA_ROOT) != handle(self.root)
            {
                return Err("Not an Orbit control");
            }
        }
        let r = bounds(self.button)?;
        if !bounds(self.root)?.contains_rect(r) || topology()?.display_containing_rect(r).is_none()
        {
            return Err("Button outside window or display");
        }
        Ok(r)
    }
}
impl InputController for ButtonInput {
    type Error = &'static str;
    fn execute(&mut self, a: &InputAction) -> Fallible<()> {
        let r = self.validate()?;
        let b = handle(self.button);
        let (down, up, key, xy) = match a {
            InputAction::Click {
                at,
                button: MouseButton::Left,
            } if r.contains(*at) && unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) } == b => {
                (
                    WM_LBUTTONDOWN,
                    WM_LBUTTONUP,
                    1,
                    (at.x - r.x) | ((at.y - r.y) << 16),
                )
            }
            InputAction::PressKey { key, modifiers }
                if key.0 == "Space"
                    && modifiers.is_empty()
                    && unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() } == b =>
            {
                (WM_KEYDOWN, WM_KEYUP, 32, 0)
            }
            _ => return Err("Only a focused Space or a left click inside this button is allowed"),
        };
        self.stop.check()?;
        self.held = Some(up);
        unsafe {
            SendMessageW(b, down, Some(WPARAM(key)), Some(LPARAM(xy as _)));
        }
        if self.validate()? != r {
            return Err("Button moved");
        }
        self.stop.check()?;
        unsafe {
            SendMessageW(
                b,
                up,
                Some(WPARAM(if key == 32 { 32 } else { 0 })),
                Some(LPARAM(xy as _)),
            );
        }
        self.held = None;
        Ok(())
    }
    fn release_all(&mut self) -> Fallible<()> {
        if self.held.is_some() {
            if owner(self.button) != unsafe { GetCurrentProcessId() } {
                return Err("Control release unconfirmed");
            }
            unsafe {
                SendMessageW(handle(self.button), WM_CANCELMODE, None, None);
                SendMessageW(handle(self.button), BM_SETSTATE, Some(WPARAM(0)), None);
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == handle(self.button)
                    || SendMessageW(handle(self.button), BM_GETSTATE, None, None).0 & 4 != 0
                {
                    return Err("Control still pressed");
                }
            }
            self.held = None;
        }
        Ok(())
    }
}
/// Opt-in smoke test against two synthetic windows only. The same routine
/// is available to the interactive Rust test and the shipped executable.
pub fn check_input() -> Fallible<()> {
    use windows::{core::w, Win32::UI::Input::KeyboardAndMouse::SetFocus};
    struct TestWindow(HWND);
    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
    unsafe {
        const ERROR: &str =
            "Synthetic input test failed. Keep the test windows visible and in focus.";
        let create = |x| -> Fallible<(TestWindow, HWND)> {
            let root = TestWindow(
                CreateWindowExW(
                    WS_EX_TOPMOST,
                    w!("STATIC"),
                    if x == 100 {
                        w!("Orbit input test - activate this title bar")
                    } else {
                        w!("Orbit decoy - no input expected")
                    },
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    x,
                    100,
                    380,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
                .map_err(|_| ERROR)?,
            );
            let button = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Synthetic target"),
                WS_VISIBLE | WS_CHILD | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                30,
                30,
                210,
                54,
                Some(root.0),
                None,
                None,
                None,
            )
            .map_err(|_| ERROR)?;
            Ok((root, button))
        };
        let (other, decoy) = create(520)?;
        let (root, button) = create(100)?;
        let _ = SetForegroundWindow(root.0);
        let _ = SetFocus(Some(button));
        // Background test launches may not own foreground permission.
        // Let the tester explicitly focus the launcher in that case.
        for _ in 0..1200 {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            if foreground() == id(root.0) {
                let _ = SetFocus(Some(button));
                if focused(id(root.0)).is_ok() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Drain the user's activation click before sending test messages.
        for _ in 0..20 {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if foreground() != id(root.0) {
            return Err("Fixture was not activated");
        }
        let _ = SetFocus(Some(button));
        let checked = |b| SendMessageW(b, BM_GETCHECK, None, None).0;
        let stop = StopToken::default();
        let mut driver = ButtonInput {
            root: id(root.0),
            button: id(button),
            stop: stop.clone(),
            held: None,
        };
        let mut capture = Capture(stop.clone());
        let target = CaptureTarget::Window(id(root.0));
        let initial = capture.observe(&target)?;
        let r = bounds(id(button))?;
        let click = InputAction::Click {
            at: Point::new(r.x + 10, r.y + 10),
            button: MouseButton::Left,
        };
        driver.execute(&click)?;
        if checked(button) != 1 || initial == capture.observe(&target)? {
            return Err(ERROR);
        }
        let key = InputAction::PressKey {
            key: KeyName("Space".into()),
            modifiers: vec![],
        };
        driver.execute(&key)?;
        if checked(button) != 0
            || driver
                .execute(&InputAction::Click {
                    at: Point::new(r.x - 1, r.y),
                    button: MouseButton::Left,
                })
                .is_ok()
        {
            return Err(ERROR);
        }
        let _ = SetForegroundWindow(other.0);
        let _ = SetFocus(Some(decoy));
        if foreground() != id(other.0)
            || driver.execute(&click).is_ok()
            || driver.execute(&key).is_ok()
            || capture.observe(&target).is_ok()
            || (checked(button), checked(decoy)) != (0, 0)
        {
            return Err(ERROR);
        }
        let _ = SetForegroundWindow(root.0);
        let _ = SetFocus(Some(button));
        focused(id(root.0)).map_err(|_| "Could not restore synthetic target")?;
        // Explicitly interrupt a press before its up event.
        SendMessageW(
            button,
            WM_LBUTTONDOWN,
            Some(WPARAM(1)),
            Some(LPARAM(10 | (10 << 16))),
        );
        if SendMessageW(button, BM_GETSTATE, None, None).0 & 4 == 0 {
            return Err("Press was not observed");
        }
        driver.held = Some(WM_LBUTTONUP);
        stop.request_stop();
        driver.release_all()?;
        if driver.execute(&key).is_ok()
            || capture.observe(&target).is_ok()
            || (checked(button), checked(decoy)) != (0, 0)
        {
            return Err(ERROR);
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
#[ignore = "Interactive Windows test. Creates two designated synthetic windows."]
fn synthetic_windows() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    check_input().unwrap();
}
