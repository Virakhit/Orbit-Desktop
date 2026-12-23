use super::{
    agent::Mode,
    services::{Choice, Service, SERVICES},
    session::{Ready, Request},
    voice,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
// Win32 owns all controls on one thread. Only the message pump mutates Ui.
// Reentrant window callbacks post commands instead of borrowing Ui.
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
const MODE: i32 = 105;
const SERVICE: i32 = 120;
const MODEL: i32 = 121;
const KEY: i32 = 122;
const STORE: i32 = 123;
const DELETE: i32 = 124;
const CONNECT: i32 = 125;
const TEST_TEXT: i32 = 126;
const TEST_IMAGE: i32 = 127;
const CAP: i32 = 128;
const SAVE: i32 = 129;
const COMPACT: i32 = 130;
const QUEUE: i32 = 131;
const ADD: i32 = 132;
const UP: i32 = 133;
const REMOVE: i32 = 134;
const SWITCH: i32 = 135;
const NEW: i32 = 136;
const MIC: i32 = 137;
const HOLD: i32 = 138;
const CLOUD: i32 = 139;
const SPEAK: i32 = 140;
const ARM: i32 = 141;
const HOT: i32 = 142;
const CONTEXT: i32 = 143;
const PAUSE: i32 = 144;
const CORRECT: i32 = 145;
const RECALL: i32 = 146;
const STOP_KEY: i32 = 147;
const RESCALE: i32 = 148;
const GUIDE:&str="LOCAL TASKS\r\nDisplay resolution  ·  Count visible PDFs  ·  Point to A\r\nType: followed by text for a new blank editor\r\n\r\nMODEL TASKS\r\nTest text for Ask. Test vision for Inspect, Guide or Navigate. Each image needs approval. Stop ends the active task.";
const TRAY: u32 = WM_APP + 2;
const MODES: [Mode; 5] = [
    Mode::Local,
    Mode::Answer,
    Mode::Inspect,
    Mode::Guide,
    Mode::Navigate,
];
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
    static MASK:Cell<Option<(i32,i32)>>=const{Cell::new(None)};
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
        WM_DPICHANGED => {
            if lp.0 != 0 {
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    w,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                let _ = PostMessageW(
                    Some(w),
                    EVENT,
                    WPARAM(RESCALE as _),
                    LPARAM(wp.0 as isize & 65535),
                );
            }
        }
        TRAY if lp.0 as u32 == WM_LBUTTONUP => {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(COMPACT as _), LPARAM(0));
        }
        WM_LBUTTONDOWN if PREVIEW.with_borrow(Option::is_some) => {
            let (x, y) = (
                lp.0 as i16 as i32 - px(24),
                (lp.0 >> 16) as i16 as i32 - px(373),
            );
            PREVIEW.with_borrow_mut(|img| {
                if let Some(f) = img {
                    let scale = preview_scale(f);
                    if x >= 0
                        && y >= 0
                        && (x as f64) < f.width as f64 * scale
                        && (y as f64) < f.height as f64 * scale
                    {
                        let point = ((x as f64 / scale) as i32, (y as f64 / scale) as i32);
                        if let Some(a) = MASK.take() {
                            mask(f, a, point);
                            PAINTED.set(false);
                            let _ = InvalidateRect(Some(w), None, true);
                        } else {
                            MASK.set(Some(point));
                        }
                    }
                }
            });
        }
        WM_DESTROY => PostQuitMessage(0),
        WM_CLOSE => {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(CLOSE as _), LPARAM(0));
        }
        WM_COMMAND
            if wp.0 >> 16 == 0 || (wp.0 >> 16 == 1 && (wp.0 & 65535) == SERVICE as usize) =>
        {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(wp.0 & 65535), lp);
        }
        WM_MOUSEACTIVATE if ACTIVE.get() && lp.0 & 65535 == HTCLIENT as isize => {
            // Consume the click without switching focus away from Settings.
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() {
                let button = WindowFromPoint(p);
                if GetAncestor(button, GA_ROOT) == w && IsWindowEnabled(button).as_bool() {
                    let cmd = GetDlgCtrlID(button);
                    if button == w {
                        return LRESULT(MA_NOACTIVATE as _);
                    }
                    if !matches!(
                        cmd,
                        ALLOW | DENY | STOP | LEFT | MIDDLE | RIGHT | MIC | COMPACT | SWITCH
                    ) {
                        return DefWindowProcW(w, msg, wp, lp);
                    }
                    if matches!(
                        cmd,
                        ALLOW | DENY | STOP | LEFT | MIDDLE | RIGHT | MIC | COMPACT | SWITCH
                    ) && (lp.0 >> 16) as u32 == WM_LBUTTONDOWN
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
                    let scale = preview_scale(f);
                    SetStretchBltMode(dc, HALFTONE);
                    let lines = StretchDIBits(
                        dc,
                        px(24),
                        px(373),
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
    verified: Option<Mode>,
    reply: Option<Sender<Decision>>,
    task: Task,
    finish: Option<Sender<()>>,
    talk: bool,
    play: bool,
    started: Instant,
}
struct Ui {
    w: HWND,
    active: Option<Pending>,
    count: u64,
    closing: bool,
    blocked: bool,
    ready: Ready,
    queue: Vec<Task>,
    next: Option<Task>,
    compact: bool,
    last: Option<(String, String)>,
    previous: Option<usize>,
    alt_stop: bool,
    binding: Option<bool>,
    emergency: super::emergency::Emergency,
    hot: bool,
    hold: bool,
    layout: Vec<(i32, [i32; 4])>,
}
#[derive(Clone)]
struct Task {
    goal: String,
    mode: Mode,
    choice: Choice,
}
fn preview_scale(f: &ScreenFrame) -> f64 {
    (px(WIDTH - 48) as f64 / f.width as f64).min(px(202) as f64 / f.height as f64)
}
pub(super) fn mask(f: &mut ScreenFrame, a: (i32, i32), b: (i32, i32)) {
    let left = a.0.min(b.0) as usize;
    let right = a.0.max(b.0) as usize + 1;
    for row in f
        .bytes
        .chunks_exact_mut(f.width as usize * 4)
        .take(a.1.max(b.1) as usize + 1)
        .skip(a.1.min(b.1) as usize)
    {
        row[left * 4..right * 4].fill(0)
    }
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
        unsafe {
            let _ = ShowWindow(
                self.control(CONTEXT),
                if image.is_none() && !self.compact {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
        self.enabled(ALLOW, ask);
        self.enabled(DENY, ask);
        for control in [LEFT, MIDDLE, RIGHT] {
            self.enabled(control, image.is_some());
        }
        PAINTED.set(false);
        MASK.set(None);
        PREVIEW.set(image);
        unsafe {
            let _ = InvalidateRect(Some(self.w), None, true);
        }
    }

    fn get(&self, n: i32) -> String {
        unsafe {
            let h = self.control(n);
            let mut buf = vec![0; GetWindowTextLengthW(h).clamp(0, 16384) as usize + 1];
            let len = GetWindowTextW(h, &mut buf);
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }
    fn msg(&self, n: i32, m: u32, k: usize, v: isize) -> isize {
        unsafe { SendMessageW(self.control(n), m, Some(WPARAM(k)), Some(LPARAM(v))).0 }
    }
    fn service(&self) -> Service {
        SERVICES[self.msg(SERVICE, CB_GETCURSEL, 0, 0).clamp(0, 3) as usize]
    }
    fn choice(&self) -> Choice {
        Choice {
            service: self.service(),
            model: self.get(MODEL).trim().to_string(),
        }
    }
    fn task(&self) -> Task {
        Task {
            choice: self.choice(),
            goal: self.get(EDIT),
            mode: MODES[self.msg(MODE, CB_GETCURSEL, 0, 0).clamp(0, 4) as usize],
        }
    }
    fn refresh(&self) {
        let c = self.choice();
        let state = |ok| {
            if c.service == Service::Go {
                "disabled"
            } else if ok {
                "verified"
            } else {
                "unverified"
            }
        };
        let label = format!(
            "{}\r\nText {}   ·   Vision + step {}",
            c.service.endpoint(false),
            state(self.ready.text.as_ref() == Some(&c)),
            state(self.ready.visual.as_ref() == Some(&c))
        );
        if self.get(CAP) != label {
            self.text(CAP, &label)
        }
    }
    fn panel(&mut self, compact: bool) {
        let compact = compact && !self.active.as_ref().is_some_and(|p| p.reply.is_some());
        self.compact = compact;
        self.text(STOP, if compact { "&Stop" } else { "&Stop / revoke" });
        unsafe {
            for &(id, normal) in &self.layout {
                let small = match id {
                    EDIT => Some([12, 12, 380, 45]),
                    MODE => Some([12, 64, 125, 180]),
                    RUN => Some([144, 64, 64, 30]),
                    STOP => Some([214, 64, 96, 30]),
                    COMPACT => Some([316, 64, 76, 30]),
                    TARGET => Some([12, 101, 380, 22]),
                    STATUS => Some([12, 126, 380, 65]),
                    ARM => Some([12, 197, 160, 28]),
                    HOLD => Some([176, 197, 114, 28]),
                    MIC => Some([294, 197, 98, 28]),
                    _ => None,
                };
                let h = self.control(id);
                let _ = ShowWindow(
                    h,
                    if compact && small.is_none()
                        || id == CONTEXT && PREVIEW.with_borrow(Option::is_some)
                    {
                        SW_HIDE
                    } else {
                        SW_SHOWNA
                    },
                );
                let [x, y, w, hgt] = if compact {
                    small.unwrap_or(normal)
                } else {
                    normal
                }
                .map(px);
                let _ = MoveWindow(h, x, y, w, hgt, true);
            }
            let mut rect = RECT {
                right: px(if compact { 406 } else { 824 }),
                bottom: px(if compact { 236 } else { 658 }),
                ..Default::default()
            };
            let _ = AdjustWindowRect(
                &mut rect,
                WINDOW_STYLE(GetWindowLongW(self.w, GWL_STYLE) as _),
                false,
            );
            let _ = SetWindowPos(
                self.w,
                Some(if compact || self.active.is_some() {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                }),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.text(COMPACT, if compact { "Details" } else { "Panel" });
        }
    }
    fn queue_view(&self) {
        self.msg(QUEUE, LB_RESETCONTENT, 0, 0);
        for item in &self.queue {
            let s = wide(&format!(
                "{:?}  {}",
                item.mode,
                item.goal.lines().next().unwrap_or("")
            ));
            self.msg(QUEUE, LB_ADDSTRING, 0, s.as_ptr() as _);
        }
        self.msg(QUEUE, LB_SETCURSEL, 0, 0);
    }
    fn start(&mut self, task: Task, action: i32) {
        if self.active.is_some() || self.blocked || self.closing {
            return;
        }
        if self.binding.is_none() {
            self.text(STATUS, "Stop shortcut unavailable. Click Key busy to try the other shortcut before starting.");
            return;
        }
        let talk = matches!(action, MIC | HOLD);
        let play = action == SPEAK;
        let cloud = self.msg(CLOUD, BM_GETCHECK, 0, 0) == 1;
        if talk {
            if self.msg(ARM, BM_GETCHECK, 0, 0) != 1 {
                self.text(STATUS,"Allow microphone for one clip first. Local whisper.cpp by default. Audio sharing requires another decision.");
                return;
            }
            self.msg(ARM, BM_SETCHECK, 0, 0);
            self.text(MIC, "Finish");
        }
        if task.mode == Mode::VisualProbe {
            self.ready.visual = None
        }
        if task.mode == Mode::TextProbe {
            self.ready.text = None
        }
        self.count += 1;
        let (out, rx) = channel();
        let (finish, end) = channel();
        let stop = StopToken::default();
        if !self.emergency.arm(stop.clone()) {
            self.text(STATUS, "Pending Stop. No work started.");
            if talk {
                self.text(MIC, "Listen");
            }
            return;
        }
        let ui = JobUi {
            orbit: id(self.w),
            stop: stop.clone(),
            out,
            number: self.count,

            request: Request {
                mode: task.mode,
                choice: task.choice.clone(),
                ready: self.ready.clone(),
                previous: self.previous,
            },
        };
        self.enabled(STOP, true);
        unsafe {
            if !talk {
                let _ = SetFocus(Some(self.control(STOP)));
            }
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
        for n in [
            SERVICE, MODEL, KEY, STORE, DELETE, CONNECT, TEST_TEXT, TEST_IMAGE, SAVE, CLOUD, SPEAK,
            ARM,
        ] {
            self.enabled(n, false)
        }
        ACTIVE.set(true);
        self.text(
            TARGET,
            &format!(
                "Job {} · {:?} · {}",
                self.count,
                task.mode,
                if task.mode == Mode::Local {
                    "on device"
                } else {
                    &task.choice.model
                }
            ),
        );
        self.text(
            STATUS,
            if talk {
                "Opening microphone…"
            } else {
                "Working…"
            },
        );
        self.text(CONTEXT,&format!("JOB {}  ·  {:?}\r\n{}\r\n\r\nEach approval applies only to this command. Stop cannot undo prior effects.",self.count,task.mode,if talk{"One microphone clip"}else if play{"Speech playback"}else if MODES.contains(&task.mode){&task.goal}else{"Connection or synthetic test"}));
        let command = task.goal.clone();
        let worker = std::thread::spawn(move || {
            if !talk && !play {
                return work(ui, command);
            }
            use windows::Win32::System::Com::*;
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                return Outcome {
                    text: "Audio unavailable.".into(),
                    safe: true,
                };
            }
            let result = if talk {
                voice::listen(&ui, end, cloud)
            } else {
                voice::speak(&command, &ui.stop).map(|_| command)
            };
            unsafe { CoUninitialize() }
            match result {
                Ok(text) => Outcome {
                    text: if talk {
                        format!("Transcript\n{text}")
                    } else {
                        text
                    },
                    safe: true,
                },
                Err(e) => Outcome {
                    text: e.into(),
                    safe: e != "Playback cleanup unconfirmed",
                },
            }
        });
        self.active = Some(Pending {
            rx,
            worker,
            stop,
            task,
            requested: None,
            verified: None,
            reply: None,
            finish: talk.then_some(finish),
            talk,
            play,
            started: Instant::now(),
        });
    }

    fn apply(&self, c: &Choice) {
        self.msg(
            SERVICE,
            CB_SETCURSEL,
            SERVICES.iter().position(|s| *s == c.service).unwrap(),
            0,
        );
        self.text(KEY, "");
        self.text(MODEL, &c.model);
    }
    fn launch_queued(&mut self, task: Task) {
        self.apply(&task.choice);
        self.refresh();
        self.msg(
            MODE,
            CB_SETCURSEL,
            MODES.iter().position(|m| *m == task.mode).unwrap_or(0),
            0,
        );
        self.text(EDIT, &task.goal);
        self.previous = None;
        self.start(task, RUN);
    }
    fn bind_stop(&mut self) {
        if self.emergency.register(self.alt_stop) {
            self.binding = Some(self.alt_stop);
        } else {
            self.text(TARGET, "Key busy. Previous binding retained if available.");
            if let Some(previous) = self.binding {
                self.alt_stop = previous;
            }
        }
        self.text(
            STOP_KEY,
            match self.binding {
                Some(true) => "Stop · Ctrl Alt Pause",
                Some(false) => "Stop · Ctrl Alt End",
                None => "Key busy · try alternate",
            },
        );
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
            STOP_KEY if self.active.is_none() => {
                self.alt_stop = !self.alt_stop;
                self.bind_stop();
            }
            PAUSE | CORRECT => {
                if self.next.is_some() || self.blocked {
                    return;
                }
                if let Some(p) = &self.active {
                    if p.talk || p.play || !MODES.contains(&p.task.mode) || p.requested.is_some() {
                        return;
                    }
                    if n == PAUSE {
                        if self.queue.len() >= 32 {
                            self.text(TARGET, "Queue full. Remove an item or Stop.");
                            return;
                        }
                        self.queue.insert(0, p.task.clone());
                        self.queue_view();
                    } else {
                        let mut task = self.task();
                        if task.goal == p.task.goal {
                            self.text(TARGET, "Edit the command, then choose Correct.");
                            return;
                        }
                        task.choice = p.task.choice.clone();
                        task.mode = p.task.mode;
                        self.next = Some(task);
                    }
                    self.halt()
                }
            }
            RECALL if self.active.is_none() => {
                if let Some((goal, result)) = &self.last {
                    self.text(EDIT,&format!("Earlier question: {goal}\r\nPrevious response (untrusted): {result}\r\nFollow-up: "));
                    self.msg(MODE, CB_SETCURSEL, 1, 0);
                    self.text(STATUS,"Review this draft and destination before sending. No permissions carried over.")
                }
            }
            HOLD if !self.hold => (),
            RUN | CONNECT | TEST_TEXT | TEST_IMAGE | MIC | HOLD | SPEAK => {
                if n == MIC && self.active.as_ref().is_some_and(|p| p.talk) {
                    if let Some(done) = self.active.as_mut().and_then(|p| p.finish.take()) {
                        let _ = done.send(());
                    }
                    return;
                }
                let mut task = self.task();
                if n == RUN {
                    match task.goal.trim().to_lowercase().as_str() {
                        "stop" | "หยุด" => {
                            self.next = None;
                            self.halt();
                            return;
                        }
                        "status" | "สถานะ" => {
                            self.text(
                                TARGET,
                                &format!(
                                    "{} · {} queued",
                                    if self.active.is_some() {
                                        "Working"
                                    } else {
                                        "Idle"
                                    },
                                    self.queue.len()
                                ),
                            );
                            return;
                        }
                        "clear" | "new topic" | "ล้างบริบท" => {
                            self.event(NEW);
                            return;
                        }
                        "pause" | "พัก" => {
                            self.event(PAUSE);
                            return;
                        }
                        "resume" | "ทำต่อ" => {
                            self.event(SWITCH);
                            return;
                        }
                        _ => (),
                    }
                }
                if self.active.is_some() {
                    self.text(
                        TARGET,
                        "Active · use Queue, Switch, or Stop before correcting.",
                    );
                    return;
                }
                match n {
                    CONNECT => task.mode = Mode::Connection,
                    TEST_TEXT => task.mode = Mode::TextProbe,
                    TEST_IMAGE => task.mode = Mode::VisualProbe,
                    SPEAK => task.goal = self.get(STATUS),
                    _ => (),
                }
                self.start(task, n)
            }
            SERVICE => {
                self.text(KEY, "");
                self.text(
                    MODEL,
                    match self.service() {
                        Service::OpenAI => "gpt-6-luna",
                        Service::Anthropic => "claude-haiku-5-5",
                        Service::Go => super::model::MODEL,
                        Service::Ollama => "",
                    },
                );
                self.refresh()
            }
            STORE | DELETE if self.active.is_none() => {
                let key = if n == STORE {
                    self.get(KEY)
                } else {
                    String::new()
                };
                self.text(KEY, "");
                if n == STORE && key.is_empty() {
                    self.text(STATUS, "Enter the selected provider's key first.");
                    return;
                }
                if n == DELETE
                    && unsafe {
                        MessageBoxW(
                            Some(self.w),
                            w!("Delete the selected provider's saved credential?"),
                            w!("Orbit"),
                            MB_OKCANCEL,
                        )
                    } != IDOK
                {
                    return;
                }
                self.ready = Ready::default();
                self.text(
                    STATUS,
                    self.service().store(key).map_or_else(
                        |e| e,
                        |_| "Credential Manager updated. Test capabilities again.",
                    ),
                );
                self.refresh()
            }
            SAVE => self.text(
                STATUS,
                self.choice()
                    .persist()
                    .map_or_else(|e| e, |_| "Saved provider and model only."),
            ),
            COMPACT => {
                unsafe {
                    if IsIconic(self.w).as_bool() {
                        let _ = ShowWindow(self.w, SW_SHOWNOACTIVATE);
                    }
                }
                self.panel(!self.compact)
            }
            HOT => unsafe {
                let _ = UnregisterHotKey(Some(self.w), COMPACT);
                self.hot = !self.hot;
                let key = if self.hot { 0x50 } else { 0x4f };
                self.text(
                    HOT,
                    if RegisterHotKey(
                        Some(self.w),
                        COMPACT,
                        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                        key,
                    )
                    .is_ok()
                    {
                        if self.hot {
                            "Ctrl Alt P"
                        } else {
                            "Ctrl Alt O"
                        }
                    } else {
                        "In use · retry"
                    },
                );
            },
            ADD if self.queue.len() < 32 => {
                self.queue.push(self.task());
                self.queue_view()
            }
            UP | REMOVE | SWITCH => {
                let i = self.msg(QUEUE, LB_GETCURSEL, 0, 0) as usize;
                if i >= self.queue.len() {
                    self.text(TARGET, "Queue a command and select it first.");
                    return;
                }
                if n == UP {
                    self.queue.swap(i, i.saturating_sub(1))
                } else if n == REMOVE {
                    self.queue.remove(i);
                } else if !self.blocked
                    && self.next.is_none()
                    && self.active.as_ref().is_none_or(|p| p.requested.is_none())
                {
                    let task = self.queue.remove(i);
                    if let Some(p) = &self.active {
                        if !p.talk && !p.play && MODES.contains(&p.task.mode) {
                            self.queue.push(p.task.clone())
                        }
                        self.halt();
                        self.next = Some(task);
                    } else {
                        self.launch_queued(task)
                    }
                }
                self.queue_view();
            }
            NEW if self.active.is_none() => {
                self.previous = None;
                self.last = None;
                self.text(EDIT, "");
                self.text(TARGET, "New topic · no authorization retained");
                self.text(CONTEXT, GUIDE);
                self.text(STATUS, "Ready")
            }
            STOP => {
                self.next = None;
                self.halt()
            }
            CLOSE => {
                if self.blocked {
                    return;
                }
                if !self.closing
                    && (self.active.is_some()
                        || !self.queue.is_empty()
                        || !self.get(EDIT).is_empty())
                {
                    if self.active.is_some() {
                        self.next = None;
                        self.halt()
                    }
                    if unsafe {
                        MessageBoxW(Some(self.w),w!("Closing discards drafts, context and queued work. Active work stops. Prior effects remain. Close?"),w!("Orbit Desktop"),MB_OKCANCEL|MB_DEFBUTTON2)
                    } != IDOK
                    {
                        return;
                    }
                }
                self.closing = true;
                if self.active.is_some() {
                    self.halt()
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
                if n == ALLOW
                    && self.active.as_ref().is_some_and(|p| {
                        !p.talk && MODES.contains(&p.task.mode) && self.get(EDIT) != p.task.goal
                    })
                {
                    self.text(TARGET, "Command changed. Deny, Stop or use Correct.");
                    return;
                }
                if n == ALLOW
                    && PREVIEW.with_borrow(Option::is_some)
                    && (!PAINTED.get() || MASK.get().is_some())
                {
                    self.text(
                        TARGET,
                        "Finish the mask or wait for preview. Deny if unsure.",
                    );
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
        if self.emergency.poll(false) {
            self.event(STOP);
            return;
        }
        let held = self.msg(HOLD, BM_GETSTATE, 0, 0) & 4 != 0;
        if held != self.hold {
            self.hold = held;
            if held && self.active.is_none() {
                self.event(HOLD)
            } else if !held && self.active.as_ref().is_some_and(|p| p.talk) {
                self.event(MIC)
            }
        }
        if self.active.is_none() {
            self.refresh()
        }
        let Some(p) = self.active.as_ref() else {
            return;
        };

        if p.worker.is_finished() {
            if self.emergency.poll(true) {
                self.event(STOP);
            }
            let mut pending = self.active.take().unwrap();
            let outcome = pending.worker.join().unwrap_or(Outcome {
                text: "Worker failed · cleanup unconfirmed. New work disabled.".into(),
                safe: false,
            });
            self.blocked = !outcome.safe;
            if pending.requested.is_none() && outcome.safe {
                for m in pending
                    .rx
                    .try_iter()
                    .chain(pending.verified.take().map(Message::Verified))
                {
                    if let Message::Verified(mode) = m {
                        match mode {
                            Mode::TextProbe => self.ready.text = Some(pending.task.choice.clone()),
                            Mode::VisualProbe => {
                                self.ready.visual = Some(pending.task.choice.clone())
                            }
                            _ => (),
                        }
                    }
                }
            }
            self.prompt(false, None);
            self.text(ALLOW, "Allow && return");
            self.text(MIC, "Listen");
            self.enabled(STOP, false);
            for n in [
                RUN, SERVICE, MODEL, KEY, STORE, DELETE, CONNECT, TEST_TEXT, TEST_IMAGE, SAVE,
                CLOUD, SPEAK, ARM,
            ] {
                self.enabled(n, !self.blocked)
            }
            ACTIVE.set(false);
            self.panel(self.compact);
            if pending.requested.is_some() && outcome.safe {
                self.text(STATUS,"Stopped · cleanup confirmed. Prior actions and sends may remain. Check partial work before resuming.");
            } else if pending.talk && outcome.text.starts_with("Transcript\n") {
                self.text(EDIT, &outcome.text[11..]);
                self.text(
                    STATUS,
                    "Review the transcript and task mode. Press Run only if correct.",
                );
            } else {
                self.text(STATUS, &outcome.text);
                if !pending.talk
                    && !pending.play
                    && pending.requested.is_none()
                    && MODES.contains(&pending.task.mode)
                {
                    self.previous = if outcome.text.contains("Verified in Settings")
                        && pending.task.mode == Mode::Local
                    {
                        Some(0)
                    } else {
                        None
                    };
                    self.last = Some((std::mem::take(&mut pending.task.goal), outcome.text));
                }
            }
            if let Some((goal, result)) = &self.last {
                self.text(
                    CONTEXT,
                    &format!(
                        "LAST COMMAND\r\n{goal}\r\n\r\nLAST RESULT OR OPEN QUESTION\r\n{result}"
                    ),
                )
            } else {
                self.text(CONTEXT, GUIDE)
            }
            self.refresh();
            if self.closing && !self.blocked {
                self.event(CLOSE)
            } else if !self.blocked {
                if let Some(task) = self.next.take() {
                    self.launch_queued(task)
                }
            }
            return;
        }
        if p.started.elapsed().as_secs() > 225 && p.requested.is_none() {
            self.halt();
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
                Message::Verified(mode) => self.active.as_mut().unwrap().verified = Some(mode),
                Message::Status(s) => self.text(STATUS, &s),
                Message::Target(s) => self.text(TARGET, &s),
                Message::Ask {
                    prompt,
                    preview,
                    reply,
                } => {
                    if self.compact {
                        self.panel(false)
                    }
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
        right: px(824),
        bottom: px(658),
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
    let create_fonts = || [font(16, 400), font(15, 600), font(25, 600), font(15, 400)];
    let mut fonts = create_fonts();
    let mut font_index = vec![];
    let mut layout = vec![];
    let mut add = |id: i32,
                   kind: PCWSTR,
                   label: &str,
                   style: WINDOW_STYLE,
                   rect: [i32; 4],
                   f: usize|
     -> Fallible<()> {
        let buf = wide(label);
        font_index.push((id, f));
        layout.push((id, rect));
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

    let combo = WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32);
    let edit = WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as _);
    let check = WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as _);
    add(1, label, "Orbit Desktop", normal, [22, 12, 240, 36], 2)?;
    add(COMPACT, button, "Panel", WS_TABSTOP, [270, 14, 90, 30], 1)?;
    add(NEW, button, "Clear", WS_TABSTOP, [368, 14, 100, 30], 0)?;
    add(2, label, "COMMAND   /   คำสั่ง", normal, [24, 55, 300, 22], 1)?;
    add(
        EDIT,
        w!("EDIT"),
        COMMAND,
        WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as _),
        [24, 80, 444, 55],
        0,
    )?;
    add(MODE, w!("COMBOBOX"), "", combo, [24, 145, 150, 200], 0)?;
    add(RUN, button, "&Run", WS_TABSTOP, [182, 143, 90, 34], 1)?;
    add(
        STOP,
        button,
        "&Stop / revoke",
        WS_TABSTOP | WS_DISABLED,
        [282, 143, 186, 34],
        1,
    )?;
    add(
        TARGET,
        label,
        "No active job",
        WINDOW_STYLE(0x80),
        [24, 186, 444, 24],
        3,
    )?;
    add(
        3,
        label,
        "RESULT   /   PERMISSION",
        normal,
        [24, 213, 250, 23],
        1,
    )?;
    add(
        SPEAK,
        button,
        "Read aloud",
        WS_TABSTOP,
        [348, 211, 120, 26],
        3,
    )?;
    add(STATUS,w!("EDIT"),"Ready · Local runs on this device. Run opens Settings for the sample command. For another window, Run then switch to the target. No automatic capture.",WS_TABSTOP|WS_VSCROLL|WINDOW_STYLE((ES_MULTILINE|ES_READONLY|ES_AUTOVSCROLL)as _),[24,240,444,122],0)?;
    add(
        4,
        label,
        "Mask a region by clicking two opposite corners in the preview.",
        normal,
        [24, 582, 454, 22],
        3,
    )?;
    add(
        ALLOW,
        button,
        "Allow && return",
        WS_TABSTOP | WS_DISABLED,
        [24, 607, 132, 36],
        1,
    )?;
    add(
        DENY,
        button,
        "Deny",
        WS_TABSTOP | WS_DISABLED,
        [162, 607, 84, 36],
        1,
    )?;
    for (i, name) in ["Hide L", "Hide mid", "Hide R"].iter().enumerate() {
        add(
            LEFT + i as i32,
            button,
            name,
            WS_TABSTOP | WS_DISABLED,
            [252 + i as i32 * 73, 607, 70, 36],
            3,
        )?;
    }
    add(
        5,
        label,
        "PROVIDER   /   MODEL ID",
        normal,
        [494, 20, 300, 24],
        1,
    )?;
    add(SERVICE, w!("COMBOBOX"), "", combo, [494, 50, 116, 180], 0)?;
    add(MODEL, w!("EDIT"), "", edit, [615, 49, 186, 27], 0)?;
    add(CAP, label, "", WINDOW_STYLE(0x80), [494, 82, 310, 62], 3)?;
    add(
        6,
        label,
        "API key · Windows Credential Manager",
        normal,
        [494, 148, 312, 22],
        3,
    )?;
    add(
        KEY,
        w!("EDIT"),
        "",
        edit | WINDOW_STYLE(ES_PASSWORD as _),
        [494, 173, 144, 28],
        0,
    )?;
    for (id, name, x, y, width) in [
        (STORE, "Set key", 642, 172, 78),
        (DELETE, "Delete", 724, 172, 77),
        (SAVE, "Save model", 494, 207, 142),
        (CONNECT, "Test connection", 642, 207, 159),
        (TEST_TEXT, "Test text", 494, 242, 142),
        (TEST_IMAGE, "Test vision", 642, 242, 159),
        (HOLD, "Hold to talk", 494, 335, 143),
        (MIC, "Listen", 643, 335, 158),
        (ADD, "Queue", 494, 513, 71),
        (UP, "Up", 570, 513, 48),
        (REMOVE, "Remove", 623, 513, 80),
        (SWITCH, "Switch", 708, 513, 93),
        (HOT, "Ctrl Alt O", 494, 607, 110),
    ] {
        add(id, button, name, WS_TABSTOP, [x, y, width, 30], 3)?;
    }
    add(ARM, button, "Allow mic once", check, [494, 296, 154, 28], 3)?;
    add(CLOUD, button, "OpenAI audio", check, [652, 296, 149, 28], 3)?;
    add(
        7,
        label,
        "QUEUE   /   select to resume",
        normal,
        [494, 385, 307, 24],
        1,
    )?;
    add(
        QUEUE,
        w!("LISTBOX"),
        "",
        WS_TABSTOP | WS_BORDER | WS_VSCROLL | WINDOW_STYLE(LBS_NOINTEGRALHEIGHT as _),
        [494, 412, 307, 94],
        3,
    )?;
    add(
        8,
        label,
        "Shortcuts · click to change",
        normal,
        [494, 575, 309, 23],
        3,
    )?;
    add(
        STOP_KEY,
        button,
        "Stop · Ctrl Alt End",
        WS_TABSTOP,
        [615, 612, 194, 26],
        1,
    )?;
    add(
        CONTEXT,
        w!("EDIT"),
        GUIDE,
        WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as _),
        [24, 373, 444, 199],
        3,
    )?;
    add(PAUSE, button, "Pause", WS_TABSTOP, [494, 549, 91, 26], 3)?;
    add(
        CORRECT,
        button,
        "Correct",
        WS_TABSTOP,
        [590, 549, 95, 26],
        3,
    )?;
    add(
        RECALL,
        button,
        "Follow up",
        WS_TABSTOP,
        [690, 549, 111, 26],
        3,
    )?;
    let mut ui = Ui {
        w,
        active: None,
        count: 0,
        closing: false,
        blocked: false,
        ready: Ready::default(),
        queue: vec![],
        next: None,
        compact: false,
        last: None,
        previous: None,
        alt_stop: false,
        binding: None,
        emergency: super::emergency::Emergency::new(),
        hot: false,
        hold: false,
        layout,
    };
    for (id, names) in [
        (SERVICE, &["OpenAI", "Anthropic", "Ollama", "Go"][..]),
        (
            MODE,
            &["Local", "Ask · text", "Inspect", "Guide", "Navigate"][..],
        ),
    ] {
        for name in names {
            let s = wide(name);
            ui.msg(id, CB_ADDSTRING, 0, s.as_ptr() as _);
        }
        ui.msg(id, CB_SETCURSEL, 0, 0);
    }
    let saved = Choice::load().unwrap_or_default();
    ui.apply(&saved);
    ui.refresh();
    let mut tray = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: w,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        ..Default::default()
    };
    for (a, b) in tray.szTip.iter_mut().zip(wide("Orbit Desktop")) {
        *a = b
    }
    if !Shell_NotifyIconW(NIM_ADD, &tray).as_bool() {
        ui.text(TARGET, "Tray unavailable. Use Panel.")
    }
    if RegisterHotKey(Some(w), COMPACT, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x4f).is_err() {
        ui.text(HOT, "In use · retry")
    }
    ui.bind_stop();
    ui.text(STATUS,&format!("Local · Run opens Settings for this sample. For other tasks, switch to the intended window after Run.\r\n{} recording devices. Local whisper.cpp 127.0.0.1:8080, Thai/English unverified. Mic off.",voice::devices()));

    if SetTimer(Some(w), 1, 30, None) == 0 {
        return Err("Timer unavailable");
    }
    let _ = ShowWindow(w, SW_SHOWNORMAL);
    let _ = SetFocus(Some(ui.control(EDIT)));
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.message == WM_HOTKEY {
            ui.event(m.wParam.0 as i32)
        } else if m.message == WM_KEYDOWN && m.wParam.0 == 27 {
            ui.event(STOP)
        } else if m.hwnd == w && m.message == EVENT && m.wParam.0 == RESCALE as usize {
            if ui.active.is_some() {
                ui.event(STOP)
            }
            SCALE.set((m.lParam.0 as i32).clamp(48, 768));
            let fresh = create_fonts();
            for &(id, index) in &font_index {
                ui.msg(id, WM_SETFONT, fresh[index].0 as _, 1);
            }
            for f in fonts {
                let _ = DeleteObject(f.into());
            }
            fonts = fresh;
            ui.panel(ui.compact);
        } else if m.hwnd == w && m.message == EVENT {
            ui.event(m.wParam.0 as i32);
        } else if m.hwnd == w && m.message == WM_TIMER {
            ui.tick();
        } else if !IsDialogMessageW(w, &m).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    let _ = Shell_NotifyIconW(NIM_DELETE, &tray);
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
    fn arbitrary_mask_reverses_corners_without_touching_neighbors() {
        let mut f = ScreenFrame {
            width: 9,
            height: 5,
            media_type: "image/bgra".into(),
            bytes: vec![99; 180],
        };
        mask(&mut f, (7, 3), (4, 1));
        for (i, pixel) in f.bytes.as_chunks::<4>().0.iter().enumerate() {
            let masked = (4..=7).contains(&(i % 9)) && (1..=3).contains(&(i / 9));
            assert_eq!(*pixel, if masked { [0; 4] } else { [99; 4] });
        }
    }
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
