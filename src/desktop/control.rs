//! Targeted control messages only. A focus race must never redirect a character
//! or mouse event into another application. No global SendInput or clipboard.
use super::{
    agent::{Op, Step},
    native::*,
    settings::Automation,
    Fallible,
};
use orbit_desktop::input::{
    validate_desktop_action, ActionScope, AttemptKey, ClickCount, DeliveryLedger, DeliveryStatus,
    DesktopAction, DispatchBlock, DispatchReport, LedgerError, Modifier, MouseButton,
    ScrollDirection,
};
use orbit_desktop::{runtime::StopToken, screen::*};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::*,
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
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
pub(super) fn class(w: WindowId) -> String {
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
    #[cfg(test)]
    pub fn fixture(t: &super::core_live::TargetIdentity) -> Self {
        Self {
            root: t.root,
            edit: t.focus,
            pid: t.pid,
            path: "fixture.exe".into(),
            born: t.born,
            rect: t.rect,
            monitor: t.monitor,
            layout: t.layout.clone(),
            dpi: 96,
        }
    }
    pub fn matches(&self, t: &super::core_live::TargetIdentity) -> bool {
        self.root == t.root
            && self.edit == t.focus
            && self.pid == t.pid
            && self.born == t.born
            && self.rect == t.rect
            && self.layout == t.layout
            && self.monitor == t.monitor
    }
    pub fn activate(&self, from: &Window, stop: &StopToken, activity: u32) -> Fallible<Window> {
        from.current(stop)?;
        if identity(self.pid)? != (self.path.clone(), self.born) || owner(self.root) != self.pid {
            return Err("Selected process changed.");
        }
        if bounds(self.root)? != self.rect || layout()? != self.layout {
            return Err("Selected window moved or display changed.");
        }
        if interaction()? != activity {
            return Err("User activity before activation.");
        }
        stop.check()?;
        if !unsafe { SetForegroundWindow(handle(self.root)) }.as_bool() {
            return Err("Windows declined activation. No further input.");
        }
        for _ in 0..20 {
            stop.check()?;
            if interaction()? != activity {
                return Err("User activity during activation.");
            }
            let fg = foreground();
            if fg == self.root {
                if let Ok(bound) = Self::bind() {
                    let mut expected = self.clone();
                    if super::core_live::coordinator().desktop_wide() {
                        expected.edit = bound.edit;
                    }
                    if bound == expected {
                        bound.current(stop)?;
                        return Ok(bound);
                    }
                }
            } else if fg.0 != 0 && fg != from.root {
                return Err("Unexpected foreground during activation.");
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(CHANGED)
    }
    pub fn bind() -> Fallible<Self> {
        let _bind = super::perf::span("bind");
        let root = foreground();
        focused(root)?;
        let current = Self::identify(root)?;
        focused(root)?;
        Ok(current)
    }
    // Metadata only. Never capture, focus or read document text while enumerating.
    pub fn ordinary(&self, stop: &StopToken) -> Fallible<Vec<Self>> {
        self.current(stop)?;
        let mut roots = Vec::<WindowId>::new();
        unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> windows::core::BOOL {
            if IsWindowVisible(h).as_bool()
                && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool()
                && !IsIconic(h).as_bool()
                && GetWindow(h, GW_OWNER).is_err()
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
                    == 0
            {
                (*(l.0 as *mut Vec<WindowId>)).push(id(h));
            }
            windows::core::BOOL(1)
        }
        unsafe { EnumWindows(Some(collect), LPARAM(&mut roots as *mut _ as isize)) }
            .map_err(|_| CHANGED)?;
        let mut out = vec![self.clone()];
        for root in roots {
            stop.check()?;
            if root != self.root {
                if let Ok(w) = Self::identify(root) {
                    if !w.path.ends_with("\\notepad.exe")
                        && !matches!(
                            class(root).as_str(),
                            "progman" | "workerw" | "shell_traywnd"
                        )
                    {
                        out.push(w);
                    }
                }
            }
        }
        self.current(stop)?;
        Ok(out)
    }
    // A previously approved source may remain visible behind another app.
    // Never focus, capture, or adopt a different root for a background readback.
    pub(super) fn check_source(&self, stop: &StopToken) -> Fallible<()> {
        stop.check()?;
        let mut expected = self.clone();
        if foreground() != self.root {
            expected.edit = self.root;
        }
        if unsafe {
            !IsWindowVisible(handle(self.root)).as_bool() || IsIconic(handle(self.root)).as_bool()
        } || Self::identify(self.root)? != expected
        {
            return Err(CHANGED);
        }
        stop.check()
    }
    fn identify(root: WindowId) -> Fallible<Self> {
        let mut affinity = 0;
        if unsafe { GetWindowDisplayAffinity(handle(root), &mut affinity) }.is_err()
            || affinity != 0
        {
            return Err(PROTECTED);
        }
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
        let tid = unsafe { GetWindowThreadProcessId(handle(root), None) };
        if tid == 0 {
            return Err(CHANGED);
        }
        unsafe { GetGUIThreadInfo(tid, &mut info) }.map_err(|_| CHANGED)?;
        // Inactive threads can report no focus or focus in another window.
        // The slot identifies a root only. Bind actual focus after activation.
        let edit = if foreground() != root {
            root
        } else {
            id(info.hwndFocus)
        };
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
                "bash.exe",
                "wsl.exe",
                "mintty",
                "putty.exe",
                "wezterm",
                "alacritty",
                "terminal",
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
    pub fn app_matches(&self, app: &str) -> bool {
        match app {
            "settings" => super::settings::Target::identify().is_ok_and(|t| t.window == self.root),
            "explorer" => {
                self.path.ends_with("\\explorer.exe") && class(self.root) == "cabinetwclass"
            }
            "notepad" => self.path.ends_with("\\notepad.exe") && class(self.root) == "notepad",
            _ => false,
        }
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
        let now = Self::bind()?;
        if now != *self {
            return Err(if self.root != now.root {
                "Foreground window changed. No further input."
            } else if self.edit != now.edit {
                "Focused control changed. Check the target."
            } else if self.rect != now.rect {
                "Window moved or resized. Check the target."
            } else if self.layout != now.layout {
                "Display layout changed. Check the target."
            } else {
                "Process identity, monitor or DPI changed. Re-select the target."
            });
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
        self.preview_frame(frame, stop)
    }

    /// Exclude the OS caret from both the original preview and comparisons.
    /// Only an ordinary focused EDIT can supply this tiny region. A changed
    /// caret location changes the mask. Text edits always use full readback.
    pub(super) fn preview_frame(
        &self,
        mut frame: ScreenFrame,
        stop: &StopToken,
    ) -> Fallible<ScreenFrame> {
        self.current(stop)?;
        if class(self.edit) == "edit" {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as _,
                ..Default::default()
            };
            unsafe { GetGUIThreadInfo(0, &mut info) }.map_err(|_| CHANGED)?;
            if id(info.hwndCaret) == self.edit {
                let r = info.rcCaret;
                let width = r.right.saturating_sub(r.left);
                let height = r.bottom.saturating_sub(r.top);
                // GUITHREADINFO includes IME padding (16 by 16 for a
                // one-pixel caret on the Thai/English 96 DPI test host).
                if (0..=24).contains(&width) && (1..=96).contains(&height) {
                    let mut pt = POINT {
                        x: r.left,
                        y: r.top,
                    };
                    if !unsafe { ClientToScreen(info.hwndCaret, &mut pt) }.as_bool() {
                        return Err(CHANGED);
                    }
                    let x = pt.x.saturating_sub(self.rect.x);
                    let y = pt.y.saturating_sub(self.rect.y);
                    if x >= 0 && y >= 0 && x < frame.width as i32 && y < frame.height as i32 {
                        let right = (x + 3).min(frame.width as i32);
                        let bottom = (y + height + 2).min(frame.height as i32);
                        for row in y..bottom {
                            let start = (row as usize * frame.width as usize + x as usize) * 4;
                            frame.bytes[start..start + (right - x) as usize * 4].fill(0)
                        }
                    }
                }
            }
        }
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
    /// Builds the platform-neutral action-scope binding for this verified
    /// window. It is a comparison binding, not a permission grant.
    #[allow(dead_code)]
    pub fn scope(&self) -> ActionScope {
        ActionScope {
            window: self.root,
            pid: self.pid,
            created_at: self.born,
            focus: self.edit,
            monitor: self.monitor,
            topology: self.layout.revision(),
            bounds: self.rect,
        }
    }
    /// Bounded full-window inventory of list items (for example the File
    /// Explorer fixture). Unlike [`Window::items`], offscreen and virtualized
    /// items are included. When `materialize` is true, items with an empty
    /// name are brought into view with `ScrollItemPattern.ScrollIntoView`
    /// and re-read, bounded by `max_items` (clamped to 4096).
    ///
    /// `complete` is true only when every enumerated item was read; callers
    /// must not present a partial inventory as a total.
    #[allow(dead_code)]
    pub fn inventory(
        &self,
        stop: &StopToken,
        materialize: bool,
        max_items: usize,
    ) -> Fallible<Inventory> {
        if !self.path.ends_with("\\explorer.exe") {
            return Err("Full inventory is limited to a File Explorer folder window.");
        }
        let limit = max_items.clamp(1, MAX_INVENTORY_ITEMS);
        self.inspect(stop)?;
        let api = Automation::new()?.0;
        let mut items = Vec::new();
        let mut truncated = false;
        let mut incomplete = false;
        let mut materialized = 0usize;
        unsafe {
            let root = api
                .ElementFromHandle(handle(self.root))
                .map_err(|_| CHANGED)?;
            let cond = api
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &windows::Win32::System::Variant::VARIANT::from(UIA_ListItemControlTypeId.0),
                )
                .map_err(|_| CHANGED)?;
            let list = root
                .FindAll(TreeScope_Descendants, &cond)
                .map_err(|_| CHANGED)?;
            let total = list.Length().map_err(|_| CHANGED)?;
            if total < 0 {
                return Err(CHANGED);
            }
            if total as usize > limit {
                truncated = true;
            }
            let count = (total as usize).min(limit);
            for index in 0..count {
                stop.check()?;
                let item = list.GetElement(index as i32).map_err(|_| CHANGED)?;
                if item.CurrentIsPassword().map_err(|_| PROTECTED)?.as_bool() {
                    return Err(PROTECTED);
                }
                if item.CurrentProcessId().map_err(|_| CHANGED)? as u32 != self.pid {
                    return Err(CHANGED);
                }
                let mut name = item.CurrentName().map_err(|_| CHANGED)?.to_string();
                let mut offscreen = item.CurrentIsOffscreen().map_err(|_| CHANGED)?.as_bool();
                if name.trim().is_empty() && materialize {
                    if let Ok(pattern) = item.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(
                        UIA_ScrollItemPatternId,
                    ) {
                        if pattern.ScrollIntoView().is_ok() {
                            materialized += 1;
                            std::thread::sleep(std::time::Duration::from_millis(15));
                            name = item.CurrentName().map_err(|_| CHANGED)?.to_string();
                            offscreen = item.CurrentIsOffscreen().map_err(|_| CHANGED)?.as_bool();
                        }
                    }
                }
                if name.trim().is_empty() {
                    incomplete = true;
                    continue;
                }
                let bounds = pixels(item.CurrentBoundingRectangle().map_err(|_| CHANGED)?);
                items.push(InventoryItem {
                    name,
                    bounds,
                    offscreen,
                });
            }
        }
        self.current(stop)?;
        Ok(Inventory {
            items,
            complete: !truncated && !incomplete,
            materialized,
        })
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
    pub(super) fn transfer_target(&self, stop: &StopToken) -> Fallible<()> {
        self.blank(stop)?;
        if !self.app_matches("notepad") {
            // Only an ordinary single-control pad, never a form or web view.
            unsafe {
                if class(self.edit) != "edit"
                    || GetWindow(handle(self.root), GW_CHILD).ok() != Some(handle(self.edit))
                    || GetWindow(handle(self.edit), GW_HWNDNEXT).is_ok()
                    || !IsWindowVisible(handle(self.edit)).as_bool()
                {
                    return Err(LIMITED);
                }
            }
        }
        self.current(stop)
    }
    /// Independent freshness guard for a small, focused multiline document.
    /// Never copied into a prompt or persisted. Some Win32 applications return
    /// cached pixels for a child EDIT even though the document has changed.
    pub(super) fn editor_state(
        &self,
        stop: &StopToken,
    ) -> Fallible<Option<(String, usize, usize)>> {
        self.inspect(stop)?;
        if self.eligible().is_err() {
            return Ok(None);
        }
        // EDIT indexes include both units of CRLF.
        let text = self.read_raw()?;
        let line = send(self.edit, 0xce, 0, 0)?; // EM_GETFIRSTVISIBLELINE
        let selection = send(self.edit, 0xb0, 0, 0)?; // EM_GETSEL
        self.current(stop)?;
        Ok(Some((text, line, selection)))
    }
    pub fn read(&self) -> Fallible<String> {
        Ok(self.read_raw()?.replace("\r\n", "\n").replace('\r', "\n"))
    }
    fn read_raw(&self) -> Fallible<String> {
        let mut buf = [0u16; 4098];
        let n = send(self.edit, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as _)?;
        if n >= buf.len() - 1 || n != send(self.edit, WM_GETTEXTLENGTH, 0, 0)? {
            return Err("Cannot verify full editor text.");
        }
        String::from_utf16(&buf[..n]).map_err(|_| UNKNOWN)
    }
    pub(super) fn expected_selection(
        &self,
        p: &Step,
        goal: &str,
        text: &str,
        sel: usize,
    ) -> Option<(usize, usize)> {
        // EM_CHARFROMPOS takes packed coordinates only on a standard EDIT.
        if class(self.edit) != "edit" {
            return None;
        }
        selection_range(p, goal, text, sel, |x, y| {
            let point = self.point(x, y).ok()?;
            let hit = send(self.edit, 0xd7, 0, point).ok()?;
            Some(hit & 0xffff)
        })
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
/// Predict only ranges we can establish before delivery. Positions are UTF-16
/// offsets in the unchanged document, independent of subsequent scrolling.
pub(super) fn selection_range(
    p: &Step,
    goal: &str,
    text: &str,
    sel: usize,
    hit: impl Fn(i32, i32) -> Option<usize>,
) -> Option<(usize, usize)> {
    let len = text.encode_utf16().count();
    let (a, b) = (sel & 0xffff, sel >> 16);
    if a > b || b > len {
        return None;
    }
    let goal = goal.to_lowercase();
    let full = [
        "select all",
        "entire text",
        "entire document",
        "whole text",
        "everything",
        "all text",
        "whole document",
        "เลือกทั้งหมด",
        "เลือกข้อความทั้งหมด",
    ]
    .iter()
    .any(|term| goal.contains(term));
    let line = [
        "entire line",
        "whole line",
        "full line",
        "select the first line",
        "select first line",
        "entire first line",
        "whole first line",
        "ทั้งบรรทัด",
        "ทั้งแถว",
        "เลือกบรรทัดแรก",
    ]
    .iter()
    .any(|term| goal.contains(term));
    // A proposal cannot define what an unspecified word, substring or
    // secondary line means. Report delivery only for such semantic goals.
    if (p.operation == Op::Drag || p.operation == Op::Click)
        && !full
        && !line
        && (goal.contains("select") || goal.contains("เลือก"))
    {
        return None;
    }
    let first = text.split(['\r', '\n']).next()?.encode_utf16().count();
    let range = match p.operation {
        Op::Drag => {
            let x = hit(p.x, p.y)?;
            let y = hit(p.end_x, p.end_y)?;
            if x == y {
                return None;
            }
            (x.min(y), x.max(y))
        }
        Op::Click => {
            let x = hit(p.x, p.y)?;
            (x, x)
        }
        Op::Key if p.text == "Ctrl+A" && len > 0 => (0, len),
        Op::Key if a == b && text.is_ascii() && !text.contains(['\r', '\n']) => {
            match p.text.as_str() {
                "Shift+Left" => (a.checked_sub(1)?, a),
                "Shift+Right" => (a, a + 1),
                "Left" => {
                    let x = a.checked_sub(1)?;
                    (x, x)
                }
                "Right" => (a + 1, a + 1),
                "Home" => (0, 0),
                "End" => (len, len),
                _ => return None,
            }
        }
        _ => return None,
    };
    if range.1 > len
        || (full && range != (0, len))
        || (line
            && (range != (0, first)
                || (first != len && !goal.contains("first line") && !goal.contains("บรรทัดแรก"))))
    {
        return None;
    }
    Some(range)
}

pub(super) fn send(w: WindowId, msg: u32, key: usize, value: isize) -> Fallible<usize> {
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
/// Hard bound on items returned by one File Explorer inventory.
#[allow(dead_code)]
pub const MAX_INVENTORY_ITEMS: usize = 4096;

/// One item enumerated from a bounded window inventory.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryItem {
    /// Visible item name as reported by UIA.
    pub name: String,
    /// Item bounding rectangle in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Whether UIA currently flags the item as offscreen.
    pub offscreen: bool,
}

/// Bounded list-item inventory of one verified window.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    /// Items that could be read, including offscreen ones.
    pub items: Vec<InventoryItem>,
    /// True only when every enumerated item was read within the bound.
    pub complete: bool,
    /// Number of items brought into view to read their names.
    pub materialized: usize,
}

#[allow(dead_code)]
impl Inventory {
    /// Counts items with the exact extension when the inventory is complete.
    ///
    /// Returns `None` for an incomplete inventory, so a partial listing can
    /// never be reported as a verified total.
    pub fn count_extension(&self, extension: &str) -> Option<usize> {
        if !self.complete {
            return None;
        }
        let suffix = format!(".{}", extension.trim_start_matches('.'));
        Some(
            self.items
                .iter()
                .filter(|item| {
                    item.name
                        .to_ascii_lowercase()
                        .ends_with(&suffix.to_ascii_lowercase())
                })
                .count(),
        )
    }
}

pub(super) fn drag_path(p: &Step) -> Fallible<Vec<(i32, i32)>> {
    let dx = i64::from(p.end_x) - i64::from(p.x);
    let dy = i64::from(p.end_y) - i64::from(p.y);
    let distance = dx.abs().max(dy.abs());
    if distance == 0 || distance > 8192 {
        return Err(CHANGED);
    }
    let count = (distance / 14).clamp(6, 24).min(distance);
    Ok((1..=count)
        .map(|i| {
            (
                (i64::from(p.x) + dx * i / count) as i32,
                (i64::from(p.y) + dy * i / count) as i32,
            )
        })
        .collect())
}
pub struct Driver<'a> {
    pub window: &'a Window,
    pub stop: &'a StopToken,
    intervention: u32,
    held: Vec<(u32, usize, isize)>,
    #[allow(dead_code)]
    ledger: DeliveryLedger,
}
impl<'a> Driver<'a> {
    pub fn new(window: &'a Window, stop: &'a StopToken) -> Self {
        Self {
            window,
            stop,
            intervention: 0,
            held: vec![],
            ledger: DeliveryLedger::new(),
        }
    }
    fn before_input(&self) -> Fallible<()> {
        self.window.current(self.stop)?;
        if interaction()? != self.intervention {
            return Err(CHANGED);
        }
        self.stop.check()
    }
    fn dispatch(&self, msg: u32, key: usize, value: isize) -> Fallible<()> {
        self.before_input()?;
        send(self.window.edit, msg, key, value).map(|_| ())
    }
    fn press(&mut self, down: (u32, usize, isize), up: (u32, usize, isize)) -> Fallible<()> {
        self.before_input()?;
        // A rejected press has no release. Once sent, even a timeout may
        // have delivered the press, so keep its release until acknowledged.
        self.held.push(up);
        send(self.window.edit, down.0, down.1, down.2).map(|_| ())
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
            super::perf::event("released");
        }
        Ok(())
    }
    pub(super) fn scroll_verified(&mut self, p: &Step, activity: u32) -> Fallible<()> {
        let w = self.window;
        w.inspect(self.stop)?;
        if p.operation != Op::Scroll || interaction()? != activity {
            return Err(CHANGED);
        }
        if w.eligible().is_err() {
            return w.scroll(self.stop, p, activity);
        }
        w.point(p.x, p.y)?;
        const FIRST_VISIBLE_LINE: u32 = 0xCE;
        let before = send(w.edit, FIRST_VISIBLE_LINE, 0, 0)?;
        self.intervention = activity;
        self.input_from_baseline(p, "")?;
        let after = send(w.edit, FIRST_VISIBLE_LINE, 0, 0)?;
        if (p.text == "down" && after > before) || (p.text == "up" && after < before) {
            Ok(())
        } else {
            Err(UNKNOWN)
        }
    }
    pub fn input(&mut self, p: &Step, goal: &str, activity: u32) -> Fallible<()> {
        // Preserve activity from before cursor motion and final validation.
        self.intervention = activity;
        self.input_from_baseline(p, goal)
    }
    /// Continue only an exact, previously approved edit, with no global keystrokes.
    pub(super) fn append_verified(&self, prefix: &str, chunk: &str, activity: u32) -> Fallible<()> {
        let w = self.window;
        w.inspect(self.stop)?;
        w.eligible()?;
        if interaction()? != activity || self.intervention != activity || w.read()? != prefix {
            return Err("Editor changed before dispatch. Inspect any partial text.");
        }
        let mut expected = prefix.to_owned();
        for ch in chunk.chars() {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                self.dispatch(WM_CHAR, if *unit == 10 { 13 } else { *unit } as _, 1)?;
            }
            expected.push(ch);
            self.stop.check()?;
            if w.read()? != expected {
                return Err("Text changed while typing. No retry. Check partial edits.");
            }
        }
        w.current(self.stop)
    }
    pub(super) fn begin_edit(&mut self) -> Fallible<u32> {
        self.intervention = interaction()?;
        Ok(self.intervention)
    }
    pub(super) fn drag(
        &mut self,
        p: &Step,
        activity: u32,
        cursor: &super::marks::Cursor,
    ) -> Fallible<()> {
        let w = self.window;
        w.inspect(self.stop)?;
        w.eligible()?;
        if p.operation != Op::Drag || interaction()? != activity {
            return Err(CHANGED);
        }
        self.intervention = activity;
        let start = w.point(p.x, p.y)?;
        let path = drag_path(p)?;
        // Preflight every hit before pressing. Validate each again during motion.
        for &(x, y) in &path {
            self.stop.check()?;
            w.point(x, y)?;
        }
        self.press((WM_LBUTTONDOWN, 1, start), (WM_LBUTTONUP, 0, start))?;
        for (x, y) in path {
            self.stop.check()?;
            w.current(self.stop)?;
            let point = w.point(x, y)?;
            self.dispatch(WM_MOUSEMOVE, 1, point)?;
            self.held[0].2 = point;
            cursor.track(w, x, y, false)?;
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        self.stop.check()?;
        w.current(self.stop)?;
        if interaction()? != activity || w.point(p.end_x, p.end_y)? != self.held[0].2 {
            return Err(CHANGED);
        }
        self.release()?;
        cursor.track(w, p.end_x, p.end_y, true)
    }
    fn input_from_baseline(&mut self, p: &Step, goal: &str) -> Fallible<()> {
        let w = self.window;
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
                self.append_verified("", &p.text, self.intervention)?;
            }
            Op::Key => {
                let key = match p.text.as_str() {
                    "Ctrl+A" => {
                        let len = w.read_raw()?.encode_utf16().count();
                        if len == 0 || len > 4096 {
                            return Err(LIMITED);
                        }
                        self.dispatch(0xb1, 0, -1)?;
                        if send(w.edit, 0xb0, 0, 0)? >> 16 != len {
                            return Err(UNKNOWN);
                        }
                        return Ok(());
                    }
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
                self.press((WM_KEYDOWN, key, 1), (WM_KEYUP, key, 0xc0000001))?;
                self.release()?;
            }
            Op::RightClick => {
                let a = w.point(p.x, p.y)?;
                self.press((WM_RBUTTONDOWN, 2, a), (WM_RBUTTONUP, 0, a))?;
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
                    let down = if i == 0 {
                        WM_LBUTTONDOWN
                    } else {
                        WM_LBUTTONDBLCLK
                    };
                    self.press((down, 1, a), (WM_LBUTTONUP, 0, b))?;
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

    /// Structured dispatch for the widened [DesktopAction] vocabulary inside
    /// the same verified blank multiline editor scope as [Driver::input].
    ///
    /// Bounded duplicate protection: each (observation revision, action) pair
    /// is recorded in a bounded ledger. Only exact text read-back, verified
    /// selection extension, and verified scroll line movement are reported
    /// Confirmed; pointer/move/key deliveries without semantic read-back are
    /// reported Dispatched. Uncertain deliveries stay in the ledger and are
    /// never retried automatically. Right-click and middle-click, Enter/Tab
    /// editing keys, and non-editor controls are refused as Unsupported here.
    #[allow(dead_code)]
    pub fn perform(
        &mut self,
        observation: ObservationRevision,
        activity: u32,
        action: &DesktopAction,
    ) -> DispatchReport {
        if validate_desktop_action(action).is_err() {
            return DispatchReport::blocked(observation, DispatchBlock::InvalidAction);
        }
        if self.stop.cancelled() {
            return DispatchReport::blocked(observation, DispatchBlock::StopRequested);
        }
        let w = self.window;
        let inside = |p: Point| w.rect.contains(p);
        let in_scope = match action {
            DesktopAction::MovePointer { at }
            | DesktopAction::Click { at, .. }
            | DesktopAction::Scroll { at, .. } => inside(*at),
            DesktopAction::Drag { from, to, .. } => inside(*from) && inside(*to),
            DesktopAction::PressKey { .. } | DesktopAction::TypeText { .. } => true,
        };
        if !in_scope {
            return DispatchReport::blocked(observation, DispatchBlock::OutsideScope);
        }
        let key = AttemptKey {
            observation,
            action: action.fingerprint(),
        };
        if self.ledger.contains(key) {
            return DispatchReport::blocked(observation, DispatchBlock::Duplicate);
        }
        let step = match translate(w, action) {
            Ok(step) => step,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        let Ok(before_tick) = interaction() else {
            return DispatchReport::blocked(observation, DispatchBlock::Unknown);
        };
        if before_tick != activity {
            return DispatchReport::blocked(observation, DispatchBlock::UserActivity);
        }
        self.intervention = activity;
        let scroll_before = if matches!(action, DesktopAction::Scroll { .. }) {
            send(w.edit, 0x00CE, 0, 0).ok()
        } else {
            None
        };
        let attempt = match self.ledger.begin(key) {
            Ok(attempt) => attempt,
            Err(LedgerError::Duplicate) => {
                return DispatchReport::blocked(observation, DispatchBlock::Duplicate)
            }
            Err(_) => return DispatchReport::blocked(observation, DispatchBlock::LedgerFull),
        };
        let goal = match action {
            DesktopAction::TypeText { text } => text.clone(),
            _ => String::new(),
        };
        let result = self.input_from_baseline(&step, &goal);
        match result {
            Ok(()) => match action {
                DesktopAction::TypeText { .. } => {
                    let _ = self.ledger.settle(attempt, DeliveryStatus::Confirmed);
                    DispatchReport::confirmed(observation)
                }
                DesktopAction::PressKey { key, modifiers }
                    if modifiers.len() == 1
                        && modifiers[0] == Modifier::Shift
                        && matches!(key.0.as_str(), "Left" | "Right") =>
                {
                    let _ = self.ledger.settle(attempt, DeliveryStatus::Confirmed);
                    DispatchReport::confirmed(observation)
                }
                DesktopAction::Scroll { direction, .. } => {
                    let moved = match (scroll_before, send(w.edit, 0x00CE, 0, 0).ok()) {
                        (Some(before), Some(after)) => match direction {
                            ScrollDirection::Up => after < before,
                            ScrollDirection::Down => after > before,
                            _ => false,
                        },
                        _ => false,
                    };
                    if moved {
                        let _ = self.ledger.settle(attempt, DeliveryStatus::Confirmed);
                        DispatchReport::confirmed(observation)
                    } else {
                        let _ = self.ledger.settle(attempt, DeliveryStatus::Uncertain);
                        DispatchReport::uncertain(observation, DispatchBlock::EffectNotObserved)
                    }
                }
                _ => DispatchReport::delivered(observation),
            },
            Err(error) => {
                let (status, block) = if self.stop.cancelled() {
                    (DeliveryStatus::Uncertain, DispatchBlock::StopRequested)
                } else if interaction().ok() != Some(before_tick) {
                    (DeliveryStatus::Uncertain, DispatchBlock::UserActivity)
                } else if w.current(self.stop).is_err() {
                    (DeliveryStatus::Uncertain, DispatchBlock::FocusChanged)
                } else if error == UNKNOWN
                    || error.contains("Text changed while typing")
                    || error.contains("Exact text mismatch")
                {
                    (DeliveryStatus::Uncertain, DispatchBlock::EffectNotObserved)
                } else if error == LIMITED
                    || error.contains("Only a focused")
                    || error.contains("Only a verified")
                    || error.contains("Existing document")
                    || error.contains("Notepad needs")
                    || error.contains("Point covered")
                    || error.contains("Text must match")
                {
                    (DeliveryStatus::NotDispatched, DispatchBlock::Unsupported)
                } else {
                    (DeliveryStatus::Uncertain, DispatchBlock::Unknown)
                };
                let _ = self.ledger.settle(attempt, status);
                if status == DeliveryStatus::Uncertain {
                    DispatchReport::uncertain(observation, block)
                } else {
                    DispatchReport::blocked(observation, block)
                }
            }
        }
    }
}

#[allow(dead_code)]
fn translate(w: &Window, action: &DesktopAction) -> Result<Step, DispatchBlock> {
    let rel = |point: Point| -> Result<(i32, i32), DispatchBlock> {
        Ok((
            point
                .x
                .checked_sub(w.rect.x)
                .ok_or(DispatchBlock::OutsideScope)?,
            point
                .y
                .checked_sub(w.rect.y)
                .ok_or(DispatchBlock::OutsideScope)?,
        ))
    };
    let mut step = Step {
        version: 1,
        job: 0,
        observation: 1,
        target: String::new(),
        operation: Op::Move,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        text: String::new(),
        precondition: "current".into(),
        evidence: "changed".into(),
    };
    match action {
        DesktopAction::MovePointer { at } => {
            let (x, y) = rel(*at)?;
            step.operation = Op::Move;
            step.x = x;
            step.y = y;
        }
        DesktopAction::Click {
            at,
            button: MouseButton::Left,
            count,
        } => {
            let (x, y) = rel(*at)?;
            step.operation = match count {
                ClickCount::Single => Op::Click,
                ClickCount::Double => Op::DoubleClick,
            };
            step.x = x;
            step.y = y;
        }
        DesktopAction::Click { .. } => return Err(DispatchBlock::Unsupported),
        DesktopAction::Scroll { at, direction } => {
            let (x, y) = rel(*at)?;
            step.operation = Op::Scroll;
            step.x = x;
            step.y = y;
            step.text = match direction {
                ScrollDirection::Up => "up",
                ScrollDirection::Down => "down",
                _ => return Err(DispatchBlock::Unsupported),
            }
            .into();
        }
        DesktopAction::Drag {
            from,
            to,
            button: MouseButton::Left,
        } => {
            let (x, y) = rel(*from)?;
            let (end_x, end_y) = rel(*to)?;
            step.operation = Op::Drag;
            step.x = x;
            step.y = y;
            step.end_x = end_x;
            step.end_y = end_y;
        }
        DesktopAction::Drag { .. } => return Err(DispatchBlock::Unsupported),
        DesktopAction::PressKey { key, modifiers } => {
            if modifiers.is_empty()
                && matches!(
                    key.0.as_str(),
                    "Left" | "Right" | "Up" | "Down" | "Home" | "End" | "PageUp" | "PageDown"
                )
            {
                step.operation = Op::Key;
                step.text = key.0.clone();
            } else if modifiers.len() == 1
                && modifiers[0] == Modifier::Shift
                && matches!(key.0.as_str(), "Left" | "Right")
            {
                step.operation = Op::Key;
                step.text = format!("Shift+{}", key.0);
            } else {
                return Err(DispatchBlock::Unsupported);
            }
        }
        DesktopAction::TypeText { text } => {
            step.operation = Op::Type;
            step.text = text.clone();
        }
    }
    Ok(step)
}

impl Drop for Driver<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
pub(super) mod v2_control_tests {
    use super::*;
    use orbit_desktop::input::KeyName;

    fn synthetic_window(path: &str) -> Window {
        let bounds = Rect::new(0, 0, 1920, 1080);
        let display = DisplayInfo {
            id: DisplayId(1),
            bounds,
            work_area: Rect::new(0, 0, 1920, 1040),
            is_primary: true,
            scale: DisplayScale::default(),
        };
        Window {
            root: WindowId(0x200),
            edit: WindowId(0x201),
            rect: Rect::new(100, 100, 800, 600),
            layout: DisplayTopology::new(vec![display]).unwrap(),
            pid: 4242,
            path: path.into(),
            born: 999,
            dpi: 96,
            monitor: DisplayId(1),
        }
    }

    fn revision(value: u64) -> ObservationRevision {
        ObservationRevision(value)
    }

    pub(in crate::desktop) unsafe fn check_cancelled_capture(root: HWND, edit: HWND) {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
        let mut window = synthetic_window("fixture.exe");
        window.root = id(root);
        window.edit = id(edit);
        window.pid = GetCurrentProcessId();
        window.born = identity(window.pid).unwrap().1;
        let stop = StopToken::default();
        let mut driver = Driver::new(&window, &stop);
        let stale = interaction().unwrap().wrapping_sub(1);
        let refused = driver.perform(
            revision(1),
            stale,
            &DesktopAction::TypeText {
                text: "fixture".into(),
            },
        );
        assert_eq!(refused.block, Some(DispatchBlock::UserActivity));
        assert!(!refused.dispatched && driver.ledger.is_empty());
        // Seed a held button locally. The real foreground gate must
        // never accept this desktop as a live action target.
        assert!(GetCapture().is_invalid());
        send(window.edit, WM_LBUTTONDOWN, 1, 0x50005).unwrap();
        assert_eq!(GetCapture(), edit);
        send(window.edit, WM_MOUSEMOVE, 1, 0x240050).unwrap();
        driver.held.push((WM_LBUTTONUP, 0, 0x240050));
        stop.request_stop();
        assert!(driver.dispatch(WM_MOUSEMOVE, 1, 0x50028).is_err());
        driver.release().unwrap();
        assert!(GetCapture().is_invalid());
        assert!(driver.held.is_empty());
        driver.release().unwrap();
        eprintln!(
            "stale typing refused; cancelled motion refused; EDIT capture held then released"
        );
    }

    #[test]
    fn cancelled_press_never_queues_an_unmatched_release() {
        let mut window = synthetic_window("fixture.exe");
        window.edit = WindowId(0);
        let stop = StopToken::default();
        stop.request_stop();
        let mut driver = Driver::new(&window, &stop);
        for (down, up) in [
            (WM_LBUTTONDOWN, WM_LBUTTONUP),
            (WM_LBUTTONDBLCLK, WM_LBUTTONUP),
            (WM_RBUTTONDOWN, WM_RBUTTONUP),
            (WM_KEYDOWN, WM_KEYUP),
        ] {
            assert!(driver.press((down, 1, 0), (up, 0, 0)).is_err());
            assert!(driver.held.is_empty());
            driver.release().unwrap();
        }
    }

    #[test]
    fn scope_binding_carries_identity_focus_geometry_and_topology_revision() {
        let window = synthetic_window("C:\\Windows\\explorer.exe");
        let scope = window.scope();
        assert_eq!(scope.window, WindowId(0x200));
        assert_eq!(scope.pid, 4242);
        assert_eq!(scope.created_at, 999);
        assert_eq!(scope.focus, WindowId(0x201));
        assert_eq!(scope.monitor, DisplayId(1));
        assert_eq!(scope.bounds, Rect::new(100, 100, 800, 600));
        assert_eq!(scope.topology, window.layout.revision());
        assert_eq!(
            scope.identity(),
            WindowIdentity::new(WindowId(0x200), 4242, 999)
        );

        let mut moved = synthetic_window("C:\\Windows\\explorer.exe");
        moved.rect = Rect::new(101, 100, 800, 600);
        assert_ne!(moved.scope().bounds, scope.bounds);
        let mut reborn = synthetic_window("C:\\Windows\\explorer.exe");
        reborn.born = 1000;
        assert_ne!(reborn.scope().created_at, scope.created_at);
    }

    #[test]
    fn inventory_counts_only_complete_lists_and_ignores_extension_case() {
        let item = |name: &str, offscreen: bool| InventoryItem {
            name: name.into(),
            bounds: Rect::new(0, 0, 100, 20),
            offscreen,
        };
        let complete = Inventory {
            items: vec![
                item("alpha.pdf", false),
                item("BETA.PDF", true),
                item("note.txt", false),
                item("pdf", false),
            ],
            complete: true,
            materialized: 1,
        };
        assert_eq!(complete.count_extension("pdf"), Some(2));
        assert_eq!(complete.count_extension(".PDF"), Some(2));
        assert_eq!(complete.count_extension("txt"), Some(1));
        assert_eq!(complete.count_extension("png"), Some(0));

        let partial = Inventory {
            complete: false,
            ..complete.clone()
        };
        assert_eq!(partial.count_extension("pdf"), None);
        assert_eq!(MAX_INVENTORY_ITEMS, 4096);
    }

    #[test]
    fn translate_maps_supported_editor_actions_relative_to_the_window() {
        let window = synthetic_window("C:\\Windows\\System32\\notepad.exe");
        let step = translate(
            &window,
            &DesktopAction::MovePointer {
                at: Point::new(150, 180),
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::Move);
        assert_eq!((step.x, step.y), (50, 80));

        let step = translate(
            &window,
            &DesktopAction::Click {
                at: Point::new(150, 180),
                button: MouseButton::Left,
                count: ClickCount::Double,
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::DoubleClick);
        assert_eq!((step.x, step.y), (50, 80));

        let step = translate(
            &window,
            &DesktopAction::Scroll {
                at: Point::new(150, 180),
                direction: ScrollDirection::Down,
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::Scroll);
        assert_eq!(step.text, "down");

        let step = translate(
            &window,
            &DesktopAction::Drag {
                from: Point::new(150, 180),
                to: Point::new(250, 280),
                button: MouseButton::Left,
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::Drag);
        assert_eq!((step.x, step.y, step.end_x, step.end_y), (50, 80, 150, 180));

        let step = translate(
            &window,
            &DesktopAction::PressKey {
                key: KeyName("Left".into()),
                modifiers: vec![Modifier::Shift],
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::Key);
        assert_eq!(step.text, "Shift+Left");

        let step = translate(
            &window,
            &DesktopAction::TypeText {
                text: "ทดสอบ Orbit ไทย 123\nOrbit line 2".into(),
            },
        )
        .unwrap();
        assert_eq!(step.operation, Op::Type);
        assert_eq!(step.text, "ทดสอบ Orbit ไทย 123\nOrbit line 2");
    }

    #[test]
    fn translate_refuses_right_click_editing_keys_and_unsupported_directions() {
        let window = synthetic_window("C:\\Windows\\System32\\notepad.exe");
        assert_eq!(
            translate(
                &window,
                &DesktopAction::Click {
                    at: Point::new(150, 180),
                    button: MouseButton::Right,
                    count: ClickCount::Single,
                }
            )
            .unwrap_err(),
            DispatchBlock::Unsupported
        );
        assert_eq!(
            translate(
                &window,
                &DesktopAction::PressKey {
                    key: KeyName("Enter".into()),
                    modifiers: vec![],
                }
            )
            .unwrap_err(),
            DispatchBlock::Unsupported
        );
        assert_eq!(
            translate(
                &window,
                &DesktopAction::PressKey {
                    key: KeyName("PageDown".into()),
                    modifiers: vec![Modifier::Shift],
                }
            )
            .unwrap_err(),
            DispatchBlock::Unsupported
        );
        assert_eq!(
            translate(
                &window,
                &DesktopAction::Scroll {
                    at: Point::new(150, 180),
                    direction: ScrollDirection::Left,
                }
            )
            .unwrap_err(),
            DispatchBlock::Unsupported
        );
    }

    #[test]
    fn perform_refuses_before_os_dispatch_and_leaves_ledger_untouched() {
        let window = synthetic_window("C:\\Windows\\System32\\notepad.exe");
        let stop = StopToken::default();
        let mut driver = Driver::new(&window, &stop);

        let invalid = driver.perform(
            revision(1),
            0,
            &DesktopAction::PressKey {
                key: KeyName("bad key".into()),
                modifiers: vec![],
            },
        );
        assert_eq!(invalid.status, DeliveryStatus::NotDispatched);
        assert_eq!(invalid.block, Some(DispatchBlock::InvalidAction));
        assert!(!invalid.dispatched);

        let right = driver.perform(
            revision(1),
            0,
            &DesktopAction::Click {
                at: Point::new(150, 180),
                button: MouseButton::Right,
                count: ClickCount::Single,
            },
        );
        assert_eq!(right.status, DeliveryStatus::NotDispatched);
        assert_eq!(right.block, Some(DispatchBlock::Unsupported));

        let outside = driver.perform(
            revision(1),
            0,
            &DesktopAction::MovePointer {
                at: Point::new(50, 50),
            },
        );
        assert_eq!(outside.status, DeliveryStatus::NotDispatched);
        assert_eq!(outside.block, Some(DispatchBlock::OutsideScope));

        stop.request_stop();
        let stopped = driver.perform(
            revision(1),
            0,
            &DesktopAction::MovePointer {
                at: Point::new(150, 180),
            },
        );
        assert_eq!(stopped.status, DeliveryStatus::NotDispatched);
        assert_eq!(stopped.block, Some(DispatchBlock::StopRequested));
        assert!(driver.ledger.is_empty());
        assert!(driver.held.is_empty());
    }
}
