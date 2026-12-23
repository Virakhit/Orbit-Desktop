//! Win32 owns all controls on one thread. Only the message pump mutates Ui.
//! Reentrant window callbacks post commands instead of borrowing Ui.
use super::{native::*, worker::*, Fallible};
use orbit_desktop::{runtime::StopToken, screen::ScreenFrame};
use std::{
    cell::{Cell, RefCell},
    sync::mpsc::*,
    thread::JoinHandle,
    time::Instant,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const RUN: i32 = 101;
const STOP: i32 = 102;
const ALLOW: i32 = 103;
const DENY: i32 = 104;
const GO: i32 = 105;
const EDIT: i32 = 106;
const STATUS: i32 = 107;
const TARGET: i32 = 108;
const LEFT: i32 = 111;
const MIDDLE: i32 = 112;
const RIGHT: i32 = 113;
const CLOSE: i32 = 110;
const EVENT: u32 = WM_APP + 1;
const WIDTH: i32 = 492;
thread_local! {
    static PAINTED:Cell<bool>=const{Cell::new(false)};
    static ACTIVE:Cell<bool>=const{Cell::new(false)};
    static SCALE:Cell<i32>=const{Cell::new(96)};
    static PREVIEW:RefCell<Option<ScreenFrame>>=const{RefCell::new(None)};
}
fn px(x: i32) -> i32 {
    (x * SCALE.get() + 48) / 96
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => PostQuitMessage(0),
        WM_CLOSE => {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(CLOSE as _), LPARAM(0));
        }
        WM_COMMAND if wp.0 >> 16 == 0 => {
            let _ = PostMessageW(Some(w), EVENT, wp, lp);
        }
        WM_MOUSEACTIVATE if ACTIVE.get() && lp.0 & 65535 == HTCLIENT as isize => {
            // Consume the click without switching focus away from Settings.
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() {
                let button = WindowFromPoint(p);
                if GetAncestor(button, GA_ROOT) == w && IsWindowEnabled(button).as_bool() {
                    let cmd = GetDlgCtrlID(button);
                    if matches!(cmd, ALLOW | DENY | STOP | LEFT | MIDDLE | RIGHT)
                        && (lp.0 >> 16) as u32 == WM_LBUTTONDOWN
                    {
                        let _ = PostMessageW(Some(w), EVENT, WPARAM(cmd as _), LPARAM(0));
                    }
                }
            }
            return LRESULT(MA_NOACTIVATEANDEAT as isize);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            PREVIEW.with_borrow(|img| {
                if let Some(f) = img {
                    let (width, height) = (f.width as i32, f.height as i32);
                    let info = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as _,
                            biWidth: width,
                            biHeight: -height,
                            biPlanes: 1,
                            biBitCount: 32,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let scale =
                        (px(WIDTH - 48) as f64 / width as f64).min(px(76) as f64 / height as f64);
                    SetStretchBltMode(dc, HALFTONE);
                    let lines = StretchDIBits(
                        dc,
                        px(24),
                        px(438),
                        (width as f64 * scale) as _,
                        (height as f64 * scale) as _,
                        0,
                        0,
                        width,
                        height,
                        Some(f.bytes.as_ptr().cast()),
                        &info,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    if lines > 0 {
                        PAINTED.set(true);
                    }
                }
            });
            let _ = EndPaint(w, &ps);
        }
        _ => return DefWindowProcW(w, msg, wp, lp),
    }
    LRESULT(0)
}

struct Pending {
    rx: Receiver<Message>,
    worker: JoinHandle<Outcome>,
    stop: StopToken,
    requested: Option<Instant>,
    reply: Option<Sender<Decision>>,
    remote: bool,
}
struct Ui {
    w: HWND,
    active: Option<Pending>,
    count: u64,
    closing: bool,
    blocked: bool,
}
fn redact(f: &mut ScreenFrame, third: usize) {
    for row in f.bytes.chunks_exact_mut(f.width as usize * 4) {
        let x = |i: usize| (f.width as usize * i / 3) * 4;
        row[x(third)..x(third + 1)].fill(0);
    }
}
impl Ui {
    fn control(&self, n: i32) -> HWND {
        unsafe { GetDlgItem(Some(self.w), n) }.unwrap_or_default()
    }
    fn text(&self, n: i32, s: &str) {
        let buf = wide(s);
        unsafe {
            let _ = SetWindowTextW(self.control(n), PCWSTR(buf.as_ptr()));
        }
    }
    fn enabled(&self, n: i32, on: bool) {
        unsafe {
            let _ = EnableWindow(self.control(n), on);
        }
    }
    fn prompt(&self, ask: bool, image: Option<ScreenFrame>) {
        self.enabled(ALLOW, ask);
        self.enabled(DENY, ask);
        for control in [LEFT, MIDDLE, RIGHT] {
            self.enabled(control, image.is_some());
        }
        PAINTED.set(false);
        PREVIEW.set(image);
        unsafe {
            let _ = InvalidateRect(Some(self.w), None, true);
        }
    }
    fn start(&mut self) {
        if self.active.is_some() || self.blocked {
            return;
        }
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(self.control(EDIT), &mut buf) };
        let command = String::from_utf16_lossy(&buf[..len as usize]);
        let remote = unsafe { SendMessageW(self.control(GO), BM_GETCHECK, None, None) }.0 == 1;
        self.count += 1;
        let (out, rx) = channel();
        let stop = StopToken::default();
        let ui = JobUi {
            orbit: id(self.w),
            stop: stop.clone(),
            out,
            number: self.count,
            remote,
        };
        self.enabled(STOP, true);
        unsafe {
            let _ = SetFocus(Some(self.control(STOP)));
            let _ = SetWindowPos(
                self.w,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        for n in [RUN, GO, EDIT] {
            self.enabled(n, false);
        }
        ACTIVE.set(true);
        self.text(TARGET, "Looking for Windows Settings");
        self.text(STATUS, "Starting…");
        let worker = std::thread::spawn(move || work(ui, command));
        self.active = Some(Pending {
            rx,
            worker,
            stop,
            remote,
            requested: None,
            reply: None,
        });
    }
    fn halt(&mut self) {
        if let Some(p) = self.active.as_mut() {
            p.stop.request_stop();
            p.requested.get_or_insert_with(Instant::now);
            p.reply = None;
            self.prompt(false, None);
            self.text(
                STATUS,
                "Stopping · admission closed. Waiting for the worker and input cleanup.",
            );
        }
    }
    fn event(&mut self, n: i32) {
        match n {
            RUN => self.start(),
            STOP => self.halt(),
            CLOSE => {
                self.closing = true;
                if self.active.is_some() {
                    self.halt();
                } else {
                    unsafe {
                        let _ = DestroyWindow(self.w);
                    }
                }
            }
            LEFT | MIDDLE | RIGHT => {
                PAINTED.set(false);
                PREVIEW.with_borrow_mut(|p| {
                    if let Some(f) = p {
                        redact(f, (n - LEFT) as usize);
                    }
                });
                unsafe {
                    let _ = InvalidateRect(Some(self.w), None, true);
                }
            }
            ALLOW | DENY => {
                if n == ALLOW && PREVIEW.with_borrow(Option::is_some) && !PAINTED.get() {
                    self.text(STATUS, "Preview not available. Deny or Stop.");
                    self.enabled(ALLOW, false);
                    return;
                }
                if let Some(reply) = self.active.as_mut().and_then(|p| p.reply.take()) {
                    let preview = PREVIEW.take();
                    self.prompt(false, None);
                    self.text(STATUS, "Checking decision…");
                    let _ = reply.send(if n == ALLOW {
                        Decision::Allow(preview)
                    } else {
                        Decision::Deny
                    });
                }
            }
            _ => (),
        }
    }
    fn tick(&mut self) {
        let Some(p) = self.active.as_ref() else {
            return;
        };
        if p.worker.is_finished() {
            let p = self.active.take().unwrap();
            let outcome = p.worker.join().unwrap_or(Outcome {
                text: "Worker failed · cleanup unconfirmed. Further work disabled.".into(),
                safe: false,
            });
            self.blocked = !outcome.safe;
            self.prompt(false, None);
            self.text(ALLOW, "Allow && return");
            self.enabled(STOP, false);
            for n in [RUN, GO, EDIT] {
                self.enabled(n, !self.blocked);
            }
            ACTIVE.set(false);
            unsafe {
                let _ = SetWindowPos(
                    self.w,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            self.text(STATUS,if p.requested.is_some() && outcome.safe{
                if p.remote{"Stopped · local cleanup confirmed. Settings may have opened. Prior sends cannot be withdrawn."}
                else{"Stopped · input released. Settings may have navigated. Result unverified."}
            }else{&outcome.text});
            if self.closing && !self.blocked {
                self.event(CLOSE);
            }
            return;
        }
        if let Some(start) = p.requested {
            if start.elapsed().as_secs() >= 2 {
                self.text(STATUS,"Stopping · cleanup unconfirmed. Waiting for Windows or the provider. No further actions allowed.");
            }
            return;
        }
        for msg in p.rx.try_iter().collect::<Vec<_>>() {
            match msg {
                Message::Status(s) => self.text(STATUS, &s),
                Message::Target(s) => self.text(TARGET, &s),
                Message::Ask {
                    prompt,
                    preview,
                    reply,
                } => {
                    self.text(STATUS, &prompt);
                    self.text(
                        ALLOW,
                        if preview.is_some() {
                            "Send once"
                        } else if prompt.starts_with("Test OpenCode") {
                            "Test once"
                        } else {
                            "Allow && return"
                        },
                    );
                    self.prompt(true, preview);
                    self.active.as_mut().unwrap().reply = Some(reply);
                }
            }
        }
    }
}

unsafe fn font(size: i32, weight: i32) -> HFONT {
    CreateFontW(
        -px(size),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        w!("Segoe UI"),
    )
}

unsafe fn app() -> Fallible<()> {
    // Windows 11 starts at build 22000. GetVersionEx is manifest-dependent.
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
    }
    let mut v = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as _,
        ..Default::default()
    };
    let mut machine = IMAGE_FILE_MACHINE::default();
    let mut native = IMAGE_FILE_MACHINE::default();
    if RtlGetVersion(&mut v) != 0
        || v.dwMajorVersion != 10
        || v.dwBuildNumber < 22000
        || IsWow64Process2(GetCurrentProcess(), &mut machine, Some(&mut native)).is_err()
        || native != IMAGE_FILE_MACHINE_AMD64
    {
        return Err("Orbit requires Windows 11 x64. No work started.");
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        .map_err(|_| "Per-monitor DPI unavailable")?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--check-input")
    {
        if MessageBoxW(
            None,
            w!("Test capture, click, Space, focus loss and Stop on two temporary Orbit windows only? No network."),
            w!("Orbit input test"), MB_OKCANCEL,
        ) != IDOK {
            return Ok(());
        }
        check_input()?;
        MessageBoxW(
            None,
            w!("Synthetic input and capture checks passed."),
            w!("Orbit input test"),
            MB_OK,
        );
        return Ok(());
    }
    SCALE.set(GetDpiForSystem() as i32);
    let instance: HINSTANCE = GetModuleHandleW(None).map_err(|_| "No module")?.into();
    let class = w!("OrbitDisplay");
    let c = WNDCLASSW {
        lpfnWndProc: Some(proc),
        lpszClassName: class,
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
        ..Default::default()
    };
    if RegisterClassW(&c) == 0 {
        return Err("Cannot register Orbit");
    }
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let mut r = RECT {
        right: px(WIDTH),
        bottom: px(586),
        ..Default::default()
    };
    AdjustWindowRect(&mut r, style, false).map_err(|_| "Window sizing failed")?;
    let w = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        w!("Orbit Desktop"),
        style,
        px(18),
        px(36),
        r.right - r.left,
        r.bottom - r.top,
        None,
        None,
        Some(instance),
        None,
    )
    .map_err(|_| "Cannot open window")?;
    let fonts = [font(16, 400), font(15, 600), font(25, 600), font(15, 400)];
    let add = |id: i32,
               kind: PCWSTR,
               label: &str,
               style: WINDOW_STYLE,
               rect: [i32; 4],
               f: usize|
     -> Fallible<()> {
        let buf = wide(label);
        let [x, y, a, b] = rect.map(px);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            kind,
            PCWSTR(buf.as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            a,
            b,
            Some(w),
            Some(HMENU(id as _)),
            Some(instance),
            None,
        )
        .map_err(|_| "Control creation failed")?;
        SendMessageW(
            h,
            WM_SETFONT,
            Some(WPARAM(fonts[f].0 as _)),
            Some(LPARAM(1)),
        );
        Ok(())
    };
    let label = w!("STATIC");
    let button = w!("BUTTON");
    let normal = WINDOW_STYLE(0);
    add(1, label, "Orbit Desktop", normal, [22, 14, 430, 36], 2)?;
    add(2, label, "COMMAND", normal, [24, 62, 406, 22], 1)?;
    add(
        EDIT,
        w!("EDIT"),
        COMMAND,
        WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_MULTILINE as u32),
        [24, 84, 444, 44],
        0,
    )?;
    add(
        GO,
        button,
        "Use OpenCode Go · DeepSeek V4.1 Flash",
        WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
        [24, 130, 444, 28],
        0,
    )?;
    add(RUN, button, "Run", WS_TABSTOP, [24, 174, 138, 40], 1)?;
    add(
        STOP,
        button,
        "Stop / revoke",
        WS_TABSTOP | WS_DISABLED,
        [174, 174, 162, 40],
        1,
    )?;
    add(3, label, "TARGET", normal, [24, 234, 420, 22], 1)?;
    add(
        TARGET,
        label,
        "Windows Settings   /   System   /   Display",
        normal,
        [24, 258, 444, 25],
        0,
    )?;
    add(
        4,
        label,
        "STATUS   /   APPROVAL",
        normal,
        [24, 294, 444, 22],
        1,
    )?;
    add(
        STATUS, label,
        "Ready · scripted provider runs locally.\r\nRun opens Settings. You approve capture and navigation separately. Allow returns to Settings.",
        normal, [24, 319, 444, 118], 3,
    )?;
    add(
        ALLOW,
        button,
        "Allow && return",
        WS_TABSTOP | WS_DISABLED,
        [24, 529, 126, 36],
        1,
    )?;
    add(
        DENY,
        button,
        "Deny",
        WS_TABSTOP | WS_DISABLED,
        [158, 529, 94, 36],
        1,
    )?;
    for (i, label) in ["Hide L", "Hide mid", "Hide R"].into_iter().enumerate() {
        add(
            LEFT + i as i32,
            button,
            label,
            WS_TABSTOP | WS_DISABLED,
            [259 + i as i32 * 71, 529, 68, 36],
            1,
        )?;
    }
    let mut ui = Ui {
        w,
        active: None,
        count: 0,
        closing: false,
        blocked: false,
    };
    if SetTimer(Some(w), 1, 30, None) == 0 {
        return Err("Timer unavailable");
    }
    let _ = ShowWindow(w, SW_SHOWNORMAL);
    let _ = SetFocus(Some(ui.control(EDIT)));
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.hwnd == w && m.message == EVENT {
            ui.event(m.wParam.0 as i32);
        } else if m.hwnd == w && m.message == WM_TIMER {
            ui.tick();
        } else if !IsDialogMessageW(w, &m).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    for f in fonts {
        let _ = DeleteObject(f.into());
    }
    Ok(())
}
pub fn run() {
    unsafe {
        if let Err(e) = app() {
            let buf = wide(e);
            MessageBoxW(
                None,
                PCWSTR(buf.as_ptr()),
                w!("Orbit Desktop"),
                MB_ICONERROR,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_redaction_removes_pixels_from_encoded_payload() {
        let mut image = ScreenFrame {
            width: 6,
            height: 2,
            media_type: "image/bgra".into(),
            bytes: vec![155; 48],
        };
        redact(&mut image, 0);
        let png = super::super::model::encode(&image).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png.bytes))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgb).unwrap();
        for line in rgb.as_chunks::<18>().0 {
            assert_eq!(&line[..6], &[0; 6]);
            assert_eq!(&line[6..], &[155; 12]);
        }
    }
}
