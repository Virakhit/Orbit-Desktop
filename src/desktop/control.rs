//! Targeted control messages only. A focus race must never redirect a character
//! or mouse event into another application. No global SendInput or clipboard.
use super::{
    agent::{Op, Step},
    native::*,
    settings::Automation,
    Fallible,
};
use orbit_desktop::{runtime::StopToken, screen::*};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::*,
        Graphics::Gdi::ScreenToClient,
        System::Threading::*,
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
};

const CHANGED: &str = "Target or focus changed. Paused, discard old coordinates and run again.";
const PROTECTED: &str =
    "Protected, elevated or unknown window. Take over manually, then start a new command.";
const UNKNOWN: &str = "Delivery unconfirmed. Check the target before continuing. No retry.";
const LIMITED:&str="Only a focused ordinary multiline Edit or fresh Notepad document is eligible. Other actions require manual control.";
pub fn interaction() -> Fallible<u32> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as _,
        ..Default::default()
    };
    if !unsafe { GetLastInputInfo(&mut i) }.as_bool() {
        return Err(CHANGED);
    }
    Ok(i.dwTime)
}
fn class(w: WindowId) -> String {
    let mut b = [0; 128];
    let n = unsafe { GetClassNameW(handle(w), &mut b) };
    String::from_utf16_lossy(&b[..n as usize]).to_lowercase()
}
fn identity(pid: u32) -> Fallible<(String, u64)> {
    unsafe {
        let p =
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|_| PROTECTED)?;
        let mut t = [FILETIME::default(); 4];
        let mut name = [0; 2048];
        let mut n = name.len() as u32;
        let result = process_integrity(p).is_ok()
            && GetProcessTimes(p, &mut t[0], &mut t[1], &mut t[2], &mut t[3]).is_ok()
            && QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n)
                .is_ok();
        let _ = CloseHandle(p);
        if !result {
            return Err(PROTECTED);
        }
        let path = String::from_utf16_lossy(&name[..n as usize]).to_lowercase();
        Ok((
            path,
            (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64,
        ))
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Window {
    pub root: WindowId,
    pub edit: WindowId,
    pub rect: Rect,
    pub layout: DisplayTopology,
    pub pid: u32,
    pub path: String,
    born: u64,
    dpi: u32,
    pub monitor: DisplayId,
}
impl Window {
    pub fn bind() -> Fallible<Self> {
        let root = foreground();
        focused(root)?;
        let pid = owner(root);
        if pid == unsafe { GetCurrentProcessId() } && !cfg!(test) {
            return Err("Choose a different application. Orbit cannot target itself.");
        }
        let (path, born) = identity(pid)?;
        let layout = layout()?;
        let rect = bounds(root)?;
        let monitor = layout
            .display_containing_rect(rect)
            .ok_or("Keep the entire unmaximized target within one display.")?
            .id;
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        unsafe { GetGUIThreadInfo(0, &mut info) }.map_err(|_| CHANGED)?;
        let edit = id(info.hwndFocus);
        let dpi = unsafe { GetDpiForWindow(handle(root)) };
        if dpi == 0
            || owner(edit) != pid
            || unsafe { GetAncestor(handle(edit), GA_ROOT) } != handle(root)
            || class(root) == "#32770"
            || [
                "credential",
                "consent.exe",
                "logonui",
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
            ]
            .iter()
            .any(|s| path.rsplit('\\').next().unwrap_or_default().contains(s))
            || unsafe { GetWindowLongW(handle(edit), GWL_STYLE) } & ES_PASSWORD != 0
                && class(edit).contains("edit")
        {
            return Err(PROTECTED);
        }
        Ok(Self {
            root,
            edit,
            rect,
            layout,
            pid,
            path,
            born,
            dpi,
            monitor,
        })
    }
    pub fn name(&self) -> String {
        format!(
            "{}  PID {}  window {:X}  {} monitor {:X} / {} dpi",
            self.path.rsplit('\\').next().unwrap_or("?"),
            self.pid,
            self.root.0,
            if self.layout.primary().id == self.monitor {
                "primary"
            } else {
                "secondary"
            },
            self.monitor.0,
            self.dpi
        )
    }
    pub fn current(&self, stop: &StopToken) -> Fallible<()> {
        stop.check()?;
        if Self::bind()? != *self {
            return Err(CHANGED);
        }
        stop.check()
    }
    pub fn inspect(&self, stop: &StopToken) -> Fallible<()> {
        self.current(stop)?;
        let uia = Automation::new()?;
        unsafe {
            let e = uia.0.GetFocusedElement().map_err(|_| PROTECTED)?;
            if e.CurrentIsPassword().map_err(|_| PROTECTED)?.as_bool()
                || !e
                    .CurrentHasKeyboardFocus()
                    .map_err(|_| PROTECTED)?
                    .as_bool()
            {
                return Err(PROTECTED);
            }
        }
        self.current(stop)
    }
    pub fn capture(&self, stop: &StopToken) -> Fallible<ScreenFrame> {
        self.inspect(stop)?;
        let frame = Capture(stop.clone())
            .observe(&CaptureTarget::Window(self.root))?
            .frame;
        self.current(stop)?;
        Ok(frame)
    }
    pub fn document_url(&self, stop: &StopToken) -> Fallible<String> {
        self.inspect(stop)?;
        let bad = "Cannot verify the browser document URL.";
        let api = Automation::new()?.0;
        unsafe {
            let root = api.ElementFromHandle(handle(self.root)).map_err(|_| bad)?;
            let cond = api
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &windows::Win32::System::Variant::VARIANT::from(UIA_DocumentControlTypeId.0),
                )
                .map_err(|_| bad)?;
            let docs = root
                .FindAll(TreeScope_Descendants, &cond)
                .map_err(|_| bad)?;
            if docs.Length().map_err(|_| bad)? != 1 {
                return Err(bad);
            }
            let doc = docs.GetElement(0).map_err(|_| bad)?;
            if doc.CurrentIsOffscreen().map_err(|_| bad)?.as_bool() {
                return Err(bad);
            }
            let pattern: IUIAutomationValuePattern = doc
                .GetCurrentPatternAs(UIA_ValuePatternId)
                .map_err(|_| bad)?;
            let url = pattern.CurrentValue().map_err(|_| bad)?.to_string();
            self.current(stop)?;
            if !url.starts_with("http://127.0.0.1:") {
                return Err(bad);
            }
            Ok(url)
        }
    }
    pub fn items(
        &self,
        stop: &StopToken,
        kind: UIA_CONTROLTYPE_ID,
    ) -> Fallible<Vec<(String, Rect)>> {
        self.inspect(stop)?;
        let api = Automation::new()?.0;
        let mut out = vec![];
        unsafe {
            let root = api
                .ElementFromHandle(handle(self.root))
                .map_err(|_| CHANGED)?;
            let cond = api
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &windows::Win32::System::Variant::VARIANT::from(kind.0),
                )
                .map_err(|_| CHANGED)?;
            let items = root
                .FindAll(TreeScope_Descendants, &cond)
                .map_err(|_| CHANGED)?;
            let n = items.Length().map_err(|_| CHANGED)?;
            if !(0..=512).contains(&n) {
                return Err("Too many controls. Narrow the view.");
            }
            for i in 0..n {
                stop.check()?;
                let item = items.GetElement(i).map_err(|_| CHANGED)?;
                if item.CurrentIsPassword().map_err(|_| PROTECTED)?.as_bool() {
                    return Err(PROTECTED);
                }
                if item.CurrentIsOffscreen().map_err(|_| CHANGED)?.as_bool() {
                    continue;
                }
                let r = pixels(item.CurrentBoundingRectangle().map_err(|_| CHANGED)?);
                if self.rect.contains_rect(r) && !r.is_empty() {
                    out.push((item.CurrentName().map_err(|_| CHANGED)?.to_string(), r))
                }
            }
        }
        self.current(stop)?;
        Ok(out)
    }
    // ScrollPattern is a bounded navigation operation. No arbitrary
    // Invoke, keyboard shortcut, or fallback to a different control.
    fn scroll(&self, stop: &StopToken, p: &Step, intervention: u32) -> Fallible<()> {
        let point = POINT {
            x: self.rect.x.checked_add(p.x).ok_or(CHANGED)?,
            y: self.rect.y.checked_add(p.y).ok_or(CHANGED)?,
        };
        let api = Automation::new()?.0;
        unsafe {
            let hit = WindowFromPoint(point);
            if GetAncestor(hit, GA_ROOT) != handle(self.root) || owner(id(hit)) != self.pid {
                return Err(CHANGED);
            }
            let mut element = api.ElementFromPoint(point).map_err(|_| CHANGED)?;
            let walker = api.ControlViewWalker().map_err(|_| CHANGED)?;
            for _ in 0..10 {
                stop.check()?;
                if element
                    .CurrentIsPassword()
                    .map_err(|_| PROTECTED)?
                    .as_bool()
                    || element.CurrentProcessId().map_err(|_| CHANGED)? as u32 != self.pid
                {
                    return Err(PROTECTED);
                }
                let r = pixels(element.CurrentBoundingRectangle().map_err(|_| CHANGED)?);
                if !self.rect.contains_rect(r) || !r.contains(Point::new(point.x, point.y)) {
                    return Err(CHANGED);
                }
                if let Ok(scroll) =
                    element.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                {
                    if scroll
                        .CurrentVerticallyScrollable()
                        .map_err(|_| CHANGED)?
                        .as_bool()
                    {
                        let before = scroll.CurrentVerticalScrollPercent().map_err(|_| CHANGED)?;
                        let down = p.text == "down";
                        if !(0.0..=100.0).contains(&before) {
                            return Err(CHANGED);
                        }
                        self.current(stop)?;
                        if WindowFromPoint(point) != hit || interaction()? != intervention {
                            return Err(CHANGED);
                        }
                        stop.check()?;
                        scroll
                            .Scroll(
                                ScrollAmount_NoAmount,
                                if down {
                                    ScrollAmount_LargeIncrement
                                } else {
                                    ScrollAmount_LargeDecrement
                                },
                            )
                            .map_err(|_| UNKNOWN)?;
                        for _ in 0..8 {
                            std::thread::sleep(std::time::Duration::from_millis(60));
                            self.current(stop)?;
                            let after =
                                scroll.CurrentVerticalScrollPercent().map_err(|_| UNKNOWN)?;
                            if (0.0..=100.0).contains(&after)
                                && if down { after > before } else { after < before }
                            {
                                return Ok(());
                            }
                        }
                        return Err(UNKNOWN);
                    }
                }
                element = walker.GetParentElement(&element).map_err(|_| LIMITED)?;
            }
        }
        Err("No verifiable scroll pattern here. Scroll manually.")
    }
    fn eligible(&self) -> Fallible<()> {
        let style = unsafe { GetWindowLongW(handle(self.edit), GWL_STYLE) };
        let c = class(self.edit);
        let app = self.path.rsplit('\\').next().unwrap_or("");
        if !(c == "edit" || c == "richeditd2dpt" && app == "notepad.exe")
            || style & ES_MULTILINE == 0
            || style & (ES_PASSWORD | ES_READONLY) != 0
            || self.root == self.edit
        {
            return Err(LIMITED);
        }
        if app == "notepad.exe" {
            let mut b = [0; 256];
            let n = unsafe { GetWindowTextW(handle(self.root), &mut b) };
            let t = String::from_utf16_lossy(&b[..n as usize]);
            if !matches!(t.as_str(), "Untitled - Notepad" | "ไม่มีชื่อ - Notepad")
            {
                return Err("Only a verified new Untitled Notepad document is supported.");
            }
        }
        Ok(())
    }
    pub fn blank(&self, stop: &StopToken) -> Fallible<()> {
        self.inspect(stop)?;
        self.eligible()?;
        if self.path.ends_with("\\notepad.exe")
            && self.items(stop, UIA_TabItemControlTypeId)?.len() != 1
        {
            return Err("Notepad needs one new tab, no restored tabs.");
        }
        if !self.read()?.is_empty() {
            return Err("Existing document. No typing permitted.");
        }
        Ok(())
    }
    pub fn read(&self) -> Fallible<String> {
        let mut buf = [0u16; 4098];
        let n = send(self.edit, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as _)?;
        if n >= buf.len() - 1 || n != send(self.edit, WM_GETTEXTLENGTH, 0, 0)? {
            return Err("Cannot verify full editor text.");
        }
        Ok(String::from_utf16(&buf[..n])
            .map_err(|_| UNKNOWN)?
            .replace("\r\n", "\n")
            .replace('\r', "\n"))
    }
    fn point(&self, x: i32, y: i32) -> Fallible<isize> {
        let mut p = POINT {
            x: self.rect.x.checked_add(x).ok_or(CHANGED)?,
            y: self.rect.y.checked_add(y).ok_or(CHANGED)?,
        };
        unsafe {
            if WindowFromPoint(p) != handle(self.edit)
                || !ScreenToClient(handle(self.edit), &mut p).as_bool()
            {
                return Err("Point covered or outside approved editor.");
            }
            let mut r = RECT::default();
            GetClientRect(handle(self.edit), &mut r).map_err(|_| CHANGED)?;
            if !pixels(r).contains(Point::new(p.x, p.y)) {
                return Err(CHANGED);
            }
        }
        Ok((p.x | (p.y << 16)) as _)
    }
}
fn send(w: WindowId, msg: u32, key: usize, value: isize) -> Fallible<usize> {
    let mut result = 0;
    if unsafe {
        SendMessageTimeoutW(
            handle(w),
            msg,
            WPARAM(key),
            LPARAM(value),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            350,
            Some(&mut result),
        )
    }
    .0 == 0
    {
        return Err(UNKNOWN);
    }
    Ok(result)
}
pub struct Driver<'a> {
    pub window: &'a Window,
    pub stop: &'a StopToken,
    intervention: u32,
    held: Vec<(u32, usize, isize)>,
}
impl<'a> Driver<'a> {
    pub fn new(window: &'a Window, stop: &'a StopToken) -> Self {
        Self {
            window,
            stop,
            intervention: 0,
            held: vec![],
        }
    }
    fn dispatch(&self, msg: u32, key: usize, value: isize) -> Fallible<()> {
        self.window.current(self.stop)?;
        if interaction()? != self.intervention {
            return Err(CHANGED);
        }
        self.stop.check()?;
        send(self.window.edit, msg, key, value).map(|_| ())
    }
    pub fn release(&mut self) -> Fallible<()> {
        while let Some(&(msg, k, v)) = self.held.last() {
            let w = self.window;
            if owner(w.edit) != w.pid
                || unsafe { GetAncestor(handle(w.edit), GA_ROOT) } != handle(w.root)
                || identity(w.pid)?.1 != w.born
            {
                return Err(UNKNOWN);
            }
            send(w.edit, msg, k, v)?;
            self.held.pop();
        }
        Ok(())
    }
    pub fn input(&mut self, p: &Step, goal: &str) -> Fallible<()> {
        let w = self.window;
        self.intervention = interaction()?;
        w.inspect(self.stop)?;
        if p.operation == Op::Scroll && w.eligible().is_err() {
            return w.scroll(self.stop, p, self.intervention);
        }
        w.eligible()?;
        match p.operation {
            Op::Type => {
                if !goal.replace("\r\n", "\n").contains(&p.text) || p.text.contains('\r') {
                    return Err("Text must match your command verbatim.");
                }
                w.blank(self.stop)?;
                // A read-back barrier between characters keeps the OS queue
                // bounded to one dispatch and catches edits in the same control.
                let mut prefix = String::new();
                for ch in p.text.chars() {
                    for unit in ch.encode_utf16(&mut [0; 2]) {
                        self.dispatch(WM_CHAR, if *unit == 10 { 13 } else { *unit } as _, 1)?;
                    }
                    prefix.push(ch);
                    self.stop.check()?;
                    if w.read()? != prefix {
                        return Err("Text changed while typing. No retry. Check partial edits.");
                    }
                    self.stop.check()?;
                }
                w.current(self.stop)?;
                if w.read()? != p.text {
                    return Err("Exact text mismatch. Partial edit possible, no retry.");
                }
            }
            Op::Key => {
                let key = match p.text.as_str() {
                    "Left" => 37,
                    "Right" => 39,
                    "Up" => 38,
                    "Down" => 40,
                    "PageUp" => 33,
                    "PageDown" => 34,
                    "End" => 35,
                    "Home" => 36,
                    "Shift+Left" | "Shift+Right" => {
                        // Extend an empty selection by one UTF-16 code unit in
                        // standard EDIT without manipulating global Shift state.
                        const EM_GETSEL: u32 = 176;
                        const EM_SETSEL: u32 = 177;
                        if class(w.edit) != "edit" {
                            return Err(LIMITED);
                        }
                        let sel = send(w.edit, EM_GETSEL, 0, 0)?;
                        let pos = sel & 65535;
                        if pos != sel >> 16 || pos == 65535 {
                            return Err(LIMITED);
                        }
                        let to = if p.text == "Shift+Left" {
                            pos.checked_sub(1).ok_or(LIMITED)?
                        } else {
                            pos + 1
                        };
                        let content = w.read()?;
                        if !content.is_ascii() || content.contains('\n') || to > content.len() {
                            return Err(LIMITED);
                        }
                        self.dispatch(EM_SETSEL, pos, to as _)?;
                        let expected = pos.min(to) | (pos.max(to) << 16);
                        if send(w.edit, EM_GETSEL, 0, 0)? != expected {
                            return Err(UNKNOWN);
                        }
                        return Ok(());
                    }
                    _ => return Err(LIMITED),
                };
                self.held.push((WM_KEYUP, key, 0xc0000001));
                self.dispatch(WM_KEYDOWN, key, 1)?;
                self.release()?;
            }
            Op::Scroll | Op::Click | Op::DoubleClick | Op::Drag | Op::Move => {
                let a = w.point(p.x, p.y)?;
                if p.operation == Op::Move {
                    return self.dispatch(WM_MOUSEMOVE, 0, a);
                }
                if p.operation == Op::Scroll {
                    return self.dispatch(WM_VSCROLL, usize::from(p.text == "down") + 2, 0);
                }
                let b = if p.operation == Op::Drag {
                    w.point(p.end_x, p.end_y)?
                } else {
                    a
                };
                for i in 0..if p.operation == Op::DoubleClick { 2 } else { 1 } {
                    self.held.push((WM_LBUTTONUP, 0, b));
                    self.dispatch(
                        if i == 0 {
                            WM_LBUTTONDOWN
                        } else {
                            WM_LBUTTONDBLCLK
                        },
                        1,
                        a,
                    )?;
                    if a != b {
                        self.dispatch(WM_MOUSEMOVE, 1, b)?
                    }
                    self.release()?;
                }
            }
            _ => return Err(LIMITED),
        }
        self.stop.check()
    }
}
impl Drop for Driver<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
