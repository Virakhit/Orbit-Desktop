pub(super) mod presentation;
use super::marks::{Appearance, Guidance};
use presentation::{Event, ShareRequest, ShareScope, Stamp, State, View};
mod panel;
mod product;
use super::core_live::coordinator;
use super::{
    agent::Mode,
    services::{Choice, Service, SERVICES},
    session::{Ready, Request},
    voice,
};
pub(super) use panel::action_speed;
use panel::*;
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

// Optional coordinator entry point, absent on v1. Never authorizes a
// frame. The coordinator must independently obtain and verify the grant.
type ShareHandler = fn(&ShareScope) -> Fallible<()>;
pub(super) static SHARE_REQUEST: std::sync::OnceLock<ShareHandler> = std::sync::OnceLock::new();
// Called only from the UI pump. Return (current snapshot, dequeued
// stamp, projection). Never register an adapter which blocks or performs I/O.
type PollLive = fn() -> Option<(Stamp, Stamp, Event)>;
pub(super) static POLL_LIVE: std::sync::OnceLock<PollLive> = std::sync::OnceLock::new();
const MASK_INPUT: i32 = 171;
const APPLY_MASK: i32 = 172;
fn prompt_current(id: i32, issued: isize, current: isize) -> bool {
    !matches!(
        id,
        ALLOW | DENY | LEFT | MIDDLE | RIGHT | SHARE | APPLY_MASK
    ) || issued == current
}
fn parse_mask(text: &str, width: u32, height: u32) -> Option<[u32; 4]> {
    let mut parts = text.split_whitespace();
    let mut number = || parts.next()?.parse::<u32>().ok();
    let (a, b, x, y) = (number()?, number()?, number()?, number()?);
    if parts.next().is_some() || a.max(x) >= width || b.max(y) >= height {
        return None;
    }
    Some([a.min(x), b.min(y), a.max(x) + 1, b.max(y) + 1])
}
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
const TEST_STREAM: i32 = 173;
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
const LIVE: i32 = 150;
const END: i32 = 151;
const MUTE: i32 = 152;
const VOICE: i32 = 153;
const ANCHOR: i32 = 154;
const BAR: i32 = 155;
const CHANNELS: i32 = 156;
const PREFS: i32 = 157;
const SPEED: i32 = 158;
const PALETTE: i32 = 159;
const FONT_SIZE: i32 = 160;
const POINTER: i32 = 161;
const CLEAR_MARKS: i32 = 162;
const SLOT: i32 = 163;
const HIDE_MARK: i32 = 164;
const DELETE_MARK: i32 = 165;
const LOAD: i32 = 166;
const SHARE: i32 = 167;
const USAGE: i32 = 168;
const MARK_STYLE: i32 = 169;
const REVOKE: i32 = 170;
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
    static THEME:Cell<usize>=const{Cell::new(0)};
    static PROMPT:Cell<isize>=const{Cell::new(0)};
    static MASKS:RefCell<Vec<[u32;4]>>=const{RefCell::new(Vec::new())};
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
        WM_ERASEBKGND => {
            let mut rect = RECT::default();
            let _ = GetClientRect(w, &mut rect);
            let dc = HDC(wp.0 as _);
            SetDCBrushColor(dc, colors().0);
            FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
            return LRESULT(1);
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = HDC(wp.0 as _);
            let id = GetDlgCtrlID(HWND(lp.0 as _));
            let (base, ink, surface, accent) = colors();
            let background = if matches!(id, STATUS | CONTEXT | EDIT | MODEL | KEY | QUEUE | CAP) {
                surface
            } else {
                base
            };
            SetTextColor(
                dc,
                if matches!(id, 1 | 2 | 3 | 5 | 7 | BAR | CHANNELS) {
                    accent
                } else {
                    ink
                },
            );
            SetBkColor(dc, background);
            SetDCBrushColor(dc, background);
            return LRESULT(GetStockObject(DC_BRUSH).0 as _);
        }
        TRAY if lp.0 as u32 == WM_RBUTTONUP => {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(STOP as _), LPARAM(0));
        }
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
                    let size = preview_size(f);
                    if x >= 0 && y >= 0 && x < size.0 && y < size.1 {
                        let point = (x, y);
                        if let Some(a) = MASK.take() {
                            let rect = mask_preview(f, size, a, point);
                            MASKS.with_borrow_mut(|m| {
                                if m.len() < 128 {
                                    m.push(rect)
                                }
                            });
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
            if wp.0 >> 16 == 0
                || (wp.0 >> 16 == EN_CHANGE as usize && (wp.0 & 65535) == MODEL as usize)
                || (wp.0 >> 16 == 1
                    && matches!(
                        (wp.0 & 65535) as i32,
                        SERVICE | MODE | SPEED | MARK_STYLE | PALETTE | FONT_SIZE
                    )) =>
        {
            let _ = PostMessageW(Some(w), EVENT, WPARAM(wp.0 & 65535), LPARAM(PROMPT.get()));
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
                        ALLOW
                            | DENY
                            | STOP
                            | LEFT
                            | MIDDLE
                            | RIGHT
                            | MIC
                            | COMPACT
                            | SWITCH
                            | PAUSE
                            | END
                            | MUTE
                            | SLOT
                            | SHARE
                            | CLEAR_MARKS
                            | HIDE_MARK
                            | DELETE_MARK
                            | ANCHOR
                            | REVOKE
                            | PREFS
                            | VOICE
                    ) {
                        return DefWindowProcW(w, msg, wp, lp);
                    }
                    if (lp.0 >> 16) as u32 == WM_LBUTTONDOWN {
                        let _ =
                            PostMessageW(Some(w), EVENT, WPARAM(cmd as _), LPARAM(PROMPT.get()));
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
                    let size = preview_size(f);
                    SetStretchBltMode(dc, HALFTONE);
                    let lines = StretchDIBits(
                        dc,
                        px(24),
                        px(373),
                        size.0,
                        size.1,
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
    stamp: Stamp,
    guidance: Guidance,
    observing: bool,
    target: String,
    review: String,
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
    view: View,
    live: Option<Instant>,
    session: u64,
    muted: bool,
    voice_panel: bool,
    settings: bool,
    ending: bool,
    anchor: usize,
    share: ShareRequest,
    share_pending: bool,
    recent_status: String,
    partial: String,
    last_tick: Option<u64>,
    appearance: Appearance,
    slot: usize,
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
    partial: Option<String>,
    mode: Mode,
    choice: Choice,
}
fn preview_size(f: &ScreenFrame) -> (i32, i32) {
    let scale = (px(WIDTH - 48) as f64 / f.width as f64).min(px(202) as f64 / f.height as f64);
    (
        ((f.width as f64 * scale) as i32).max(1),
        ((f.height as f64 * scale) as i32).max(1),
    )
}
// Mask the entire source footprint of both clicked pixels, including the
// fractional far edge. Return half-open source coordinates for review.
fn mask_preview(f: &mut ScreenFrame, size: (i32, i32), a: (i32, i32), b: (i32, i32)) -> [u32; 4] {
    let extent = |a: i32, b: i32, scaled: i32, source: u32| {
        let n = scaled as u64;
        (
            ((a.min(b) as u64 * source as u64) / n) as u32,
            ((a.max(b) as u64 + 1) * source as u64).div_ceil(n) as u32,
        )
    };
    let (l, r) = extent(a.0, b.0, size.0, f.width);
    let (t, d) = extent(a.1, b.1, size.1, f.height);
    mask(f, (l as _, t as _), ((r - 1) as _, (d - 1) as _));
    [l, t, r, d]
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
        PROMPT.set(PROMPT.get().wrapping_add(1));
        MASKS.with_borrow_mut(Vec::clear);
        let can_review = ask && self.live.is_some() && image.is_some();
        self.enabled(SHARE, can_review);
        self.text(
            SHARE,
            if can_review {
                "Review continuous sharing"
            } else {
                "One frame per approval"
            },
        );
        self.text(
            4,
            if image.is_some() {
                "Mask two corners • No secret scan • Deny if unsure"
            } else {
                "One decision per request   /   ปฏิเสธได้ทุกครั้ง"
            },
        );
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
        self.text(MASK_INPUT, "");
        self.text(
            7,
            if image.is_some() {
                "x1 y1 x2 y2"
            } else {
                "QUEUE / คิวงาน"
            },
        );
        for id in [MASK_INPUT, APPLY_MASK] {
            unsafe {
                let _ = ShowWindow(
                    self.control(id),
                    if image.is_some() { SW_SHOWNA } else { SW_HIDE },
                );
            }
        }
        for id in [PREFS, VOICE, ADD, UP, LOAD, REMOVE, SWITCH, COMPACT] {
            self.enabled(id, !ask)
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
            fast: false,
            low: false,
            service: self.service(),
            model: self.get(MODEL).trim().to_string(),
        }
    }
    fn task(&self) -> Task {
        Task {
            choice: self.choice(),
            goal: self.get(EDIT),
            partial: None,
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
            "{}\r\nText {} · SSE {} · Vision + step {}",
            c.service.endpoint(false),
            state(self.ready.text.as_ref() == Some(&c)),
            state(self.ready.text.as_ref() == Some(&c) && coordinator().streaming(&c)),
            state(self.ready.visual.as_ref() == Some(&c))
        );
        if self.get(CAP) != label {
            self.text(CAP, &label)
        }
    }
    fn queue_view(&self) {
        self.msg(QUEUE, LB_RESETCONTENT, 0, 0);
        for item in &self.queue {
            let s = wide(&format!(
                "{}{}  {}",
                if item.partial.is_some() {
                    "Paused · "
                } else {
                    ""
                },
                mode_name(item.mode),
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
        if talk && self.muted {
            return;
        }
        if action == RUN && task.goal.trim().is_empty() {
            self.text(STATUS, "Enter a command first.");
            return;
        }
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
            self.ready.visual = None;
            self.refresh();
        }
        if matches!(task.mode, Mode::TextProbe | Mode::StreamProbe) {
            coordinator().reset_stream();
            self.ready.text = None;
            self.refresh();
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
        let stamp = Stamp {
            session: if self.live.is_some() { self.session } else { 0 },
            job: self.count,
            intent: self.count,
            observation: 0,
            epoch: self.count,
        };
        if !self.view.begin(stamp) {
            stop.request_stop();
            self.emergency.poll(true);
            self.blocked = true;
            self.text(STATUS, "Previous cleanup unconfirmed. No new work.");
            return;
        }
        self.recent_status.clear();
        self.slot = 0;
        self.text(SLOT, "Main mark ›");
        let guidance = Guidance::new(id(self.w), self.appearance);
        let local_guidance = guidance.clone();
        let ui = JobUi {
            orbit: id(self.w),
            stop: stop.clone(),
            out,
            number: self.count,

            request: Request {
                origin: None,
                mode: task.mode,
                choice: task.choice.clone(),
                ready: self.ready.clone(),
                previous: self.previous,
            },
        };
        self.enabled(STOP, true);
        unsafe {
            if !talk && GetForegroundWindow() == self.w {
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
            SERVICE,
            MODEL,
            KEY,
            STORE,
            DELETE,
            CONNECT,
            TEST_TEXT,
            TEST_STREAM,
            TEST_IMAGE,
            SAVE,
            CLOUD,
            SPEAK,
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
        let live_local = self.live.is_some() && action == MIC && !cloud;
        let worker = std::thread::spawn(move || {
            local_guidance.install();
            if !talk && !play {
                return work(ui, command);
            }
            if live_local {
                return super::core_audio::listen(&ui, end);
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
            stamp,
            guidance,
            observing: false,
            target: String::new(),
            review: String::new(),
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
        self.text(USAGE, "Usage and cost unknown • See worker result");
        self.indicators();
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
    fn load_draft(&mut self, task: &Task) {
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
        self.msg(ARM, BM_SETCHECK, 0, 0);
        self.text(TARGET, "Review target and effects • Run needs fresh grants");
    }
    fn review_draft(&mut self, task: Task) {
        self.load_draft(&task);
        if let Some(partial) = task.partial {
            self.text(CONTEXT, &partial);
        }
        self.view.state = State::Review;
        self.text(STATUS,"Review this draft and prior effects. Nothing resumed. Choose Run to start with new permissions.");
        if self.compact && self.voice_panel {
            self.voice_panel = false;
            self.panel(true)
        }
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
        self.interrupt(Event::StopRequested)
    }
    fn interrupt(&mut self, why: Event) {
        if let Some(p) = &self.active {
            let core = coordinator();
            if matches!(why, Event::Pause | Event::UserTakeover)
                && !p.talk
                && !p.play
                && core.snapshot().0.is_some_and(|s| s.job.0 == p.stamp.job)
            {
                if matches!(why, Event::Pause) {
                    core.pause()
                } else {
                    core.takeover()
                }
            } else {
                p.stop.request_stop();
                core.stop();
            }
        }
        if self.active.is_some() && matches!(why, Event::StopRequested | Event::UserTakeover) {
            self.partial=format!("Last worker update • {}\r\nPrior effects unknown. Check the target before retrying.",self.recent_status);
        }
        self.msg(ARM, BM_SETCHECK, 0, 0);
        self.share = ShareRequest::default();
        self.share_pending = false;
        if let Some(p) = self.active.as_mut() {
            p.guidance.clear();
            self.view.apply(p.stamp, why);
            p.requested.get_or_insert_with(Instant::now);
            p.reply = None;
            p.review.clear();
            self.prompt(false, None);
            self.text(
                STATUS,
                "Stopping · admission closed. Waiting for the worker and input cleanup.",
            );
        }
    }
    fn clear_session(&mut self) {
        if coordinator().new_session().is_err() {
            self.blocked = true;
            self.text(STATUS, "Cleanup unconfirmed. New work locked.");
            return;
        }
        self.ready = Ready::default();
        self.live = None;
        self.ending = false;
        self.queue.clear();
        self.queue_view();
        self.last = None;
        self.partial.clear();
        self.recent_status.clear();
        self.previous = None;
        self.next = None;
        self.share = ShareRequest::default();
        self.share_pending = false;
        self.view = View::default();
        self.text(EDIT, "");
        self.text(KEY, "");
        self.msg(ARM, BM_SETCHECK, 0, 0);
        self.msg(CLOUD, BM_SETCHECK, 0, 0);
        self.text(CONTEXT, GUIDE);
        self.text(TARGET, "Session ended • No active target");
        self.refresh();
        self.text(USAGE, "Usage and cost unknown");
        self.text(
            STATUS,
            "Session cleared. Earlier actions and transmissions may remain.",
        );
        self.indicators();
    }
    fn event(&mut self, n: i32) {
        self.command(n);
        self.indicators();
    }
    fn command(&mut self, n: i32) {
        if self.closing && !matches!(n, STOP | REVOKE | CLOSE | DENY) {
            return;
        }
        if let Some(p) = &self.active {
            if p.reply.is_some()
                && !matches!(
                    n,
                    STOP | DENY
                        | ALLOW
                        | END
                        | REVOKE
                        | PAUSE
                        | CORRECT
                        | LEFT
                        | MIDDLE
                        | RIGHT
                        | MUTE
                        | SHARE
                        | APPLY_MASK
                        | CLOSE
                        | COMPACT
                )
            {
                // No other command may replace the permission text or change
                // the proposed task while a one-shot reply is outstanding.
                return;
            }
        }
        match n {
            LIVE if self.active.is_none() && !self.blocked && self.live.is_none() => {
                if let Err(e) = coordinator().new_session() {
                    self.text(STATUS, e);
                    return;
                }
                self.ready = Ready::default();
                self.refresh();
                self.session += 1;
                self.live = Some(Instant::now());
                self.msg(ARM, BM_SETCHECK, 0, 0);
                self.previous = None;
                self.last = None;
                self.partial.clear();
                self.view = View::default();
                self.text(CONTEXT, GUIDE);
                self.text(STATUS,"Live session started • Type or choose Voice. Mic and screen off. Each clip and image needs review.");
                self.text(TARGET, "No active target • Session stays in memory only");
            }
            END if self.live.is_some() => {
                self.ending = true;
                self.next = None;
                self.halt();
                if self.active.is_none() && !self.blocked {
                    self.clear_session()
                }
            }
            MUTE => {
                self.muted = !self.muted;
                self.msg(ARM, BM_SETCHECK, 0, 0);
                // The baseline clip owns its own job. Discard it without
                // finishing/transcribing. Never cancel an unrelated task.
                if self.muted && self.active.as_ref().is_some_and(|p| p.talk) {
                    coordinator().mute();
                    self.halt()
                }
            }
            VOICE => {
                self.voice_panel = !self.voice_panel;
                self.panel(true);
            }
            PREFS => {
                self.settings = !self.settings;
                self.panel(false)
            }
            ANCHOR => {
                self.anchor = self.anchor % 5 + 1;
                self.panel(true)
            }
            SPEED | MARK_STYLE | POINTER | PALETTE => self.styling(n),
            SLOT => {
                if let Some(p) = &self.active {
                    self.slot = (self.slot + 1) % p.guidance.slots();
                    self.text(
                        SLOT,
                        [
                            "Main mark ›",
                            "Pointer ›",
                            "Orbit label ›",
                            "Mark 2 ›",
                            "Mark 3 ›",
                            "Mark 4 ›",
                            "Mark 5 ›",
                            "Mark 6 ›",
                        ][self.slot],
                    );
                }
            }
            CLEAR_MARKS | HIDE_MARK | DELETE_MARK => {
                if let Some(p) = &self.active {
                    if n == CLEAR_MARKS {
                        p.guidance.clear()
                    } else {
                        p.guidance.edit(self.slot, n == DELETE_MARK)
                    }
                }
            }
            SHARE => self.review_sharing(),
            LOAD if self.active.is_none() && !self.blocked => {
                let index = self.msg(QUEUE, LB_GETCURSEL, 0, 0) as usize;
                if index < self.queue.len() {
                    let draft = self.queue.remove(index);
                    self.queue_view();
                    self.review_draft(draft)
                }
            }

            STOP_KEY if self.active.is_none() => {
                self.alt_stop = !self.alt_stop;
                self.bind_stop();
            }
            PAUSE if self.active.is_none() && !self.blocked => {
                if let Some(i) = self.queue.iter().position(|q| q.partial.is_some()) {
                    let task = self.queue.remove(i);
                    self.queue_view();
                    self.review_draft(task);
                }
            }
            PAUSE | CORRECT => {
                if self.next.is_some() || self.blocked {
                    return;
                }
                if let Some(p) = &self.active {
                    if p.talk || p.play || !MODES.contains(&p.task.mode) || p.requested.is_some() {
                        return;
                    }
                    if n == PAUSE || self.compact && self.voice_panel {
                        if self.queue.len() >= 32 {
                            self.text(TARGET, "Queue full. Remove an item or Stop.");
                            return;
                        }
                        self.queue.insert(
                            0,
                            Task {
                                partial: Some(format!(
                                    "Paused • {}\r\n{}\r\nCheck prior effects before Run.",
                                    p.target, self.recent_status
                                )),
                                ..p.task.clone()
                            },
                        );
                        self.queue_view();
                    } else {
                        let mut task = self.task();
                        if task.goal == p.task.goal {
                            self.text(TARGET, "Edit the command, then choose Correct.");
                            return;
                        }
                        task.choice = p.task.choice.clone();
                        task.mode = p.task.mode;
                        let core = coordinator();
                        let (tx, rx) = channel();
                        if self.live.is_some()
                            && core.snapshot().0.is_some_and(|stamp| {
                                stamp.job.0 == p.stamp.job
                                    && core.correct_ui(stamp, task.goal.clone(), tx).is_ok()
                            })
                        {
                            // Discard all work and replies from the old revision together.
                            let p = self.active.as_mut().unwrap();
                            p.rx = rx;
                            p.reply = None;
                            p.review.clear();
                            p.target.clear();
                            p.verified = None;
                            p.observing = false;
                            p.task = task;
                            self.view = View::default();
                            self.view.begin(p.stamp);
                            self.share = ShareRequest::default();
                            self.share_pending = false;
                            self.recent_status.clear();
                            self.previous = None;
                            self.prompt(false, None);
                            self.text(TARGET, "Correction • Target needs fresh review");
                            self.text(CONTEXT, "Check prior effects. Earlier approvals expired.");
                            self.text(
                                STATUS,
                                "Waiting for old work to stop before reviewing the correction.",
                            );
                            return;
                        }
                        self.next = Some(task);
                    }
                    self.partial = format!(
                        "Interrupted • {}\r\n{}\r\nCheck prior effects before retrying.",
                        p.target, self.recent_status
                    );
                    self.interrupt(if n == PAUSE || self.compact && self.voice_panel {
                        Event::Pause
                    } else {
                        Event::Correction
                    })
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
            RUN | CONNECT | TEST_TEXT | TEST_STREAM | TEST_IMAGE | MIC | HOLD | SPEAK => {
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
                            self.event(PAUSE);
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
                    TEST_STREAM => task.mode = Mode::StreamProbe,
                    TEST_IMAGE => task.mode = Mode::VisualProbe,
                    SPEAK => task.goal = self.get(STATUS),
                    _ => (),
                }
                self.start(task, n)
            }
            MODEL if self.active.is_none() => self.refresh(),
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
                if self.get(EDIT).trim().is_empty() {
                    return;
                }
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
                            self.queue.push(Task {
                                partial: Some(format!(
                                    "Switched • {}\r\n{}\r\nCheck prior effects before Run.",
                                    p.target, self.recent_status
                                )),
                                ..p.task.clone()
                            })
                        }
                        self.partial = format!(
                            "Switched • {}\r\n{}\r\nCheck partial effects.",
                            p.target, self.recent_status
                        );
                        self.halt();
                        self.next = Some(task);
                    } else {
                        self.review_draft(task)
                    }
                }
                self.queue_view();
            }
            NEW if self.active.is_none() => {
                self.previous = None;
                self.last = None;
                self.text(EDIT, "");
                self.partial.clear();
                self.recent_status.clear();
                self.view = View::default();
                self.text(TARGET, "New topic · no authorization retained");
                self.text(CONTEXT, GUIDE);
                self.text(USAGE, "Usage and cost unknown");
                self.text(STATUS, "Ready")
            }
            STOP | REVOKE => {
                self.next = None;
                self.halt()
            }
            CLOSE => {
                if self.blocked {
                    return;
                }
                if !self.closing
                    && (self.live.is_some()
                        || self.active.is_some()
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

            APPLY_MASK => {
                let input = self.get(MASK_INPUT);
                let rect = PREVIEW.with_borrow_mut(|p| {
                    let f = p.as_mut()?;
                    let [l, t, r, b] = parse_mask(&input, f.width, f.height)?;
                    mask(f, (l as _, t as _), ((r - 1) as _, (b - 1) as _));
                    Some([l, t, r, b])
                });
                if let Some(rect) = rect {
                    MASKS.with_borrow_mut(|m| {
                        if m.len() < 128 {
                            m.push(rect)
                        }
                    });
                    MASK.set(None);
                    PAINTED.set(false);
                    self.text(MASK_INPUT, "");
                    self.text(4, "Mask applied. Review before sending.");
                    unsafe {
                        let _ = InvalidateRect(Some(self.w), None, true);
                    }
                } else {
                    self.text(4, "Enter two in-frame pixel corners • x1 y1 x2 y2")
                }
            }
            LEFT | MIDDLE | RIGHT => {
                PAINTED.set(false);
                PREVIEW.with_borrow_mut(|p| {
                    if let Some(f) = p {
                        let i = (n - LEFT) as u32;
                        redact(f, i as usize);
                        MASKS.with_borrow_mut(|m| {
                            if m.len() < 128 {
                                m.push([f.width * i / 3, 0, f.width * (i + 1) / 3, f.height])
                            }
                        });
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
                    && (!PAINTED.get()
                        || MASK.get().is_some()
                        || !self.get(MASK_INPUT).trim().is_empty())
                {
                    self.text(
                        TARGET,
                        "Finish the mask or wait for preview. Deny if unsure.",
                    );
                    return;
                }
                let Some(p) = self.active.as_mut() else {
                    return;
                };
                if p.requested.is_some()
                    || p.stop.cancelled()
                    || p.reply.is_none()
                    || !self.view.decide(p.stamp, n == ALLOW)
                {
                    return;
                }
                if let Some(reply) = p.reply.take() {
                    let local = p.review.starts_with("Local capture /")
                        || p.review
                            .lines()
                            .next()
                            .is_some_and(|l| l.ends_with("local observation only"));
                    p.observing |= n == ALLOW && local;
                    p.review.clear();
                    let preview = PREVIEW.take();
                    self.prompt(false, None);
                    self.text(
                        STATUS,
                        if n == ALLOW {
                            "Decision sent for verification…"
                        } else {
                            "Denied • Waiting for worker…"
                        },
                    );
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
    fn review_sharing(&mut self) {
        let Some(p) = &self.active else { return };
        if p.reply.is_none()
            || p.stop.cancelled()
            || self.live.is_none()
            || !PAINTED.get()
            || MASK.get().is_some()
            || !self.get(MASK_INPUT).trim().is_empty()
        {
            return;
        }
        let Some(size) = PREVIEW.with_borrow(|f| f.as_ref().map(|f| (f.width, f.height))) else {
            return;
        };
        let masks = MASKS.with_borrow(Clone::clone);
        if masks.len() >= 128 || self.get(EDIT) != p.task.goal {
            self.text(4, "Scope changed • Deny and review a new frame.");
            return;
        }
        let scope = ShareScope {
            stamp: Stamp {
                observation: PROMPT.get() as u64,
                ..p.stamp
            },
            source: p.target.clone(),
            destination: p.task.choice.destination(),
            purpose: p.review.clone(),
            size,
            masks,
        };
        if !self.share.matches(&scope) {
            if !self.share.request(&scope, true) {
                return;
            }
            let available = if SHARE_REQUEST.get().is_some() {
                "Choose Request Live to ask the coordinator. Send once stays separate."
            } else {
                "Continuous sharing is unavailable on this worker. Send once still needs approval."
            };
            self.text(STATUS,&format!("Continuous review • Same job, window and region only. Repeated frames may incur repeated charges. Provider may retain them. Revoke stops the job.\r\n{available}\r\n{}\r\n{} masks • {} × {} • cost unknown",p.review,scope.masks.len(),size.0,size.1));
            self.text(
                SHARE,
                if SHARE_REQUEST.get().is_some() {
                    "Request Live sharing"
                } else {
                    "Back to single frame"
                },
            );
            return;
        }
        self.share = ShareRequest::default();
        if let Some(request) = SHARE_REQUEST.get() {
            if request(&scope).is_ok() {
                self.share_pending = true;
                self.enabled(SHARE, false);
                self.text(SHARE, "Requested • Revoke to stop");
                self.text(4, "Request pending • No continuous grant confirmed.");
            } else {
                self.text(4, "Request declined • Review each frame.")
            }
        } else {
            self.text(SHARE, "Review continuous sharing");
        }
        self.text(STATUS, &p.review);
    }
    fn present(&mut self, stamp: Stamp, event: Event) {
        if !self.view.apply(stamp, event) {
            return;
        }
        let v = &self.view;
        if !v.transcript.is_empty() {
            self.text(
                STATUS,
                &format!("Transcript • Review only\r\n{}", v.transcript),
            )
        } else if !v.preview.is_empty() {
            self.text(STATUS, &v.preview)
        } else if !v.stream.is_empty() {
            self.text(STATUS, &format!("Model • Unverified\r\n{}", v.stream))
        }
        self.indicators();
    }
    fn poll_live(&mut self) {
        let Some(poll) = POLL_LIVE.get() else { return };
        for _ in 0..32 {
            let Some(p) = &self.active else { break };
            if p.stop.cancelled() || p.requested.is_some() {
                break;
            }
            let Some((current, received, event)) = poll() else {
                break;
            };
            if !presentation::current_event(p.stamp.job, current, received) {
                continue;
            }
            let stamp = p.stamp;
            match event {
                // Only the worker reply channel creates an actionable prompt.
                // Only joined workers and verified cleanup can release this UI.
                Event::ApprovalNeeded
                | Event::CleanupResult(true)
                | Event::State(State::Completed | State::Stopped) => continue,
                Event::StopRequested
                | Event::State(State::Stopping)
                | Event::CleanupResult(false) => self.event(STOP),
                Event::UserTakeover | Event::State(State::UserTakeover) => {
                    self.next = None;
                    self.interrupt(Event::UserTakeover);
                    self.text(
                        STATUS,
                        "User takeover • Checking cleanup and prior effects.",
                    );
                    self.indicators();
                }
                Event::Pause | Event::State(State::Paused) | Event::Correction => {
                    self.interrupt(Event::Pause)
                }
                other => self.present(stamp, other),
            }
        }
    }
    fn tick(&mut self) {
        if self.emergency.poll(false) {
            self.event(STOP);
            return;
        }
        self.poll_live();
        if self.live.map(|i| i.elapsed().as_secs()) != self.last_tick
            || self.active.as_ref().is_some_and(|p| {
                p.guidance.active()
                    != unsafe { IsWindowEnabled(self.control(CLEAR_MARKS)).as_bool() }
            })
        {
            self.avoid_mark();
            self.indicators();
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
            let safe = outcome.safe && pending.guidance.released();
            self.blocked = !safe;
            self.share = ShareRequest::default();
            self.share_pending = false;
            self.view.apply(pending.stamp, Event::CleanupResult(safe));
            if pending.requested.is_none() && safe {
                for m in pending
                    .rx
                    .try_iter()
                    .chain(pending.verified.take().map(Message::Verified))
                {
                    if let Message::Verified(mode) = m {
                        match mode {
                            Mode::TextProbe | Mode::StreamProbe => {
                                self.ready.text = Some(pending.task.choice.clone())
                            }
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
            self.enabled(STOP, true);
            for n in [
                RUN,
                SERVICE,
                MODEL,
                KEY,
                STORE,
                DELETE,
                CONNECT,
                TEST_TEXT,
                TEST_STREAM,
                TEST_IMAGE,
                SAVE,
                CLOUD,
                SPEAK,
                ARM,
            ] {
                self.enabled(n, !self.blocked)
            }
            ACTIVE.set(false);
            self.panel(self.compact);
            self.text(TARGET, "No active target • New task requires fresh review");
            if !safe {
                self.next = None;
                self.text(STATUS,"Stopping • Cleanup unconfirmed. New work locked. Check input, mic and prior effects manually.");
                self.text(CONTEXT, &outcome.text);
                return;
            }
            if self.ending {
                self.clear_session();
                if self.closing {
                    self.event(CLOSE)
                }
                return;
            }
            if pending.requested.is_some() {
                let report = if self.view.state == State::Paused {
                    "Paused • Review prior effects. Resume loads a draft. Voice needs fresh mic consent."
                } else {
                    "Stopped · cleanup confirmed. Prior actions and sends may remain. Check partial work before resuming."
                };
                self.text(STATUS, report);
            } else if pending.talk && outcome.text.starts_with("Transcript\n") {
                if self.get(EDIT) == pending.task.goal {
                    self.text(EDIT, &outcome.text[11..]);
                } else {
                    self.text(
                        STATUS,
                        "Draft changed while listening. Discarded transcript. Review your draft.",
                    );
                    return;
                }
                if self.compact && self.voice_panel {
                    self.voice_panel = false;
                    self.panel(true)
                }
                self.text(
                    STATUS,
                    "Review the transcript and task mode. Press Run only if correct.",
                );
            } else {
                if pending.task.mode == Mode::Answer && !pending.talk && !pending.play {
                    self.text(
                        STATUS,
                        &format!("Model or service response • Unverified\r\n{}", outcome.text),
                    );
                } else {
                    self.text(STATUS, &outcome.text)
                }
                // Only the worker can attribute usage. Never promote a line
                // of model output or transcript into trusted billing metadata.
                self.text(USAGE, "Worker usage in result if reported • Cost unknown");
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
            if pending.requested.is_some() && !self.partial.is_empty() {
                self.text(CONTEXT, &self.partial);
            } else if let Some((goal, result)) = &self.last {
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
            self.indicators();
            if self.closing && !self.blocked {
                self.event(CLOSE)
            } else if !self.blocked {
                if let Some(task) = self.next.take() {
                    self.review_draft(task)
                }
            }
            return;
        }
        if p.started.elapsed().as_secs() > 225 && p.requested.is_none() {
            self.halt();
            return;
        }

        if let Some(start) = p.requested {
            if start.elapsed().as_secs() >= 2 && !self.view.unconfirmed {
                self.view.apply(p.stamp, Event::CleanupResult(false));
                self.indicators();
                self.text(STATUS,"Stopping · cleanup unconfirmed. Waiting for Windows or the provider. No further actions allowed.");
            }
            return;
        }
        let stamp = p.stamp;
        for msg in p.rx.try_iter().take(32).collect::<Vec<_>>() {
            if self
                .active
                .as_ref()
                .is_none_or(|p| p.stop.cancelled() || p.stamp != stamp)
            {
                break;
            }
            match msg {
                Message::Verified(mode) => self.active.as_mut().unwrap().verified = Some(mode),
                Message::Status(s) => {
                    let state = if s.starts_with("Listening") {
                        State::Listening
                    } else if s.starts_with("Transcribing") {
                        State::Transcribing
                    } else if s.starts_with("Capturing") {
                        State::Observing
                    } else if s.starts_with("Waiting") || s.starts_with("Select the target") {
                        State::Waiting
                    } else if s.starts_with("Rechecking") || s.contains("verifying") {
                        State::Verifying
                    } else {
                        State::Executing
                    };
                    if self.view.decision != presentation::DecisionState::Pending {
                        self.present(stamp, Event::State(state));
                        self.text(STATUS, &s);
                        self.recent_status = s;
                    }
                }
                Message::Target(s) => {
                    if let Some(p) = &mut self.active {
                        if p.reply.is_some() {
                            self.halt();
                            break;
                        }
                        p.target = s.clone()
                    }
                    self.text(TARGET, &s)
                }
                Message::Ask {
                    prompt,
                    preview,
                    reply,
                } => {
                    if !self.view.apply(stamp, Event::ApprovalNeeded) {
                        self.halt();
                        break;
                    }
                    if preview.as_ref().is_some_and(|f| {
                        f.width == 0
                            || f.height == 0
                            || f.width > 8192
                            || f.height > 8192
                            || f.bytes.len() != f.width as usize * f.height as usize * 4
                    }) {
                        self.halt();
                        break;
                    }
                    if self.compact || self.settings || unsafe { IsIconic(self.w).as_bool() } {
                        self.settings = false;
                        unsafe {
                            let _ = ShowWindow(self.w, SW_SHOWNOACTIVATE);
                        }
                        self.panel(false)
                    }
                    self.share = ShareRequest::default();
                    self.active.as_mut().unwrap().review = prompt.clone();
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
                    self.indicators();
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

// Resource 1 comes from assets/orbit.ico. Shared icons live as long as the
// module, including when Setup hands over to the bar or Diagnostics.
unsafe fn orbit_icon(instance: HINSTANCE, small: bool) -> HICON {
    let size = GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON });
    LoadImageW(
        Some(instance),
        PCWSTR(std::ptr::without_provenance(1)), // MAKEINTRESOURCEW(1)
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    )
    .map(|handle| HICON(handle.0))
    .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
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
    // A second process must not acquire a second UI controller on this desktop.
    let instance_lock = CreateMutexW(None, false, w!("Local\\OrbitDesktop.Interactive"))
        .map_err(|_| "Cannot verify interactive ownership.")?;
    if GetLastError() == ERROR_ALREADY_EXISTS {
        let _ = CloseHandle(instance_lock);
        return Err("Orbit is already open. Use its tray menu to recall it.");
    }
    // The OS releases this process-lifetime handle on exit, including Diagnostics.
    if !product::run()? {
        return Ok(());
    }
    coordinator().new_session()?;
    SCALE.set(GetDpiForSystem() as i32);
    let instance: HINSTANCE = GetModuleHandleW(None).map_err(|_| "No module")?.into();
    let class = w!("OrbitDisplay");
    let c = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hIcon: orbit_icon(instance, false),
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
        w!("Orbit · Diagnostics"),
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
    let create_fonts = |d: i32| {
        [
            font(16 + d, 400),
            font(15 + d, 600),
            font(25, 600),
            font(15 + d, 400),
        ]
    };
    let mut fonts = create_fonts(0);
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
    let read =
        WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as _);
    let plain = WINDOW_STYLE(0x80);
    add(1, label, "Orbit", normal, [24, 10, 92, 36], 2)?;
    add(BAR, label, "", plain, [118, 17, 244, 26], 1)?;
    add(COMPACT, button, "&Panel", WS_TABSTOP, [366, 12, 102, 32], 1)?;
    add(2, label, "COMMAND   /   คำสั่ง", normal, [24, 54, 215, 23], 1)?;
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
    add(MODE, w!("COMBOBOX"), "", combo, [24, 145, 151, 210], 0)?;
    add(RUN, button, "&Run", WS_TABSTOP, [181, 142, 73, 34], 1)?;
    add(
        CORRECT,
        button,
        "Correct",
        WS_TABSTOP,
        [260, 142, 88, 34],
        1,
    )?;
    add(
        STOP,
        button,
        "&Stop / หยุด",
        WS_TABSTOP,
        [354, 142, 114, 34],
        1,
    )?;
    add(
        NEW,
        button,
        "Clear topic",
        WS_TABSTOP,
        [243, 48, 108, 28],
        3,
    )?;
    add(
        RECALL,
        button,
        "Follow up",
        WS_TABSTOP,
        [357, 48, 111, 28],
        3,
    )?;
    add(
        TARGET,
        label,
        "No active target",
        plain,
        [24, 183, 444, 42],
        3,
    )?;
    add(
        3,
        label,
        "RESULT   /   การอนุญาต",
        normal,
        [24, 229, 255, 22],
        1,
    )?;
    add(
        SPEAK,
        button,
        "Read aloud",
        WS_TABSTOP,
        [348, 225, 120, 26],
        3,
    )?;
    add(STATUS, w!("EDIT"), "", read, [24, 257, 444, 107], 0)?;
    add(CONTEXT, w!("EDIT"), GUIDE, read, [24, 373, 444, 199], 3)?;
    add(
        4,
        label,
        "One decision per request   /   ปฏิเสธได้ทุกครั้ง",
        normal,
        [24, 581, 444, 22],
        3,
    )?;
    add(
        DENY,
        button,
        "&Deny",
        WS_TABSTOP | WS_DISABLED,
        [24, 607, 83, 36],
        1,
    )?;
    add(
        ALLOW,
        button,
        "Allow once",
        WS_TABSTOP | WS_DISABLED,
        [112, 607, 126, 36],
        1,
    )?;
    for (i, name) in ["Hide L", "Middle", "Hide R"].iter().enumerate() {
        add(
            LEFT + i as i32,
            button,
            name,
            WS_TABSTOP | WS_DISABLED,
            [244 + i as i32 * 76, 607, 72, 36],
            3,
        )?;
    }
    add(MASK_INPUT, w!("EDIT"), "", edit, [625, 375, 150, 29], 3)?;
    add(
        APPLY_MASK,
        button,
        "Mask pixels",
        WS_TABSTOP,
        [780, 374, 108, 31],
        3,
    )?;
    add(CHANNELS, label, "", plain, [494, 12, 400, 45], 1)?;
    for (id, name, x, width) in [
        (LIVE, "Start Live", 494, 101),
        (MUTE, "Mute", 601, 75),
        (PAUSE, "Pause", 682, 83),
        (END, "End session", 771, 117),
    ] {
        add(id, button, name, WS_TABSTOP, [x, 60, width, 31], 1)?;
    }
    add(
        5,
        label,
        "PROVIDER   /   MODEL ID",
        normal,
        [494, 108, 247, 23],
        1,
    )?;
    add(
        PREFS,
        button,
        "&Settings",
        WS_TABSTOP,
        [750, 101, 138, 30],
        1,
    )?;
    add(SERVICE, w!("COMBOBOX"), "", combo, [494, 139, 138, 180], 0)?;
    add(MODEL, w!("EDIT"), "", edit, [639, 138, 249, 28], 0)?;
    add(CAP, w!("EDIT"), "", read, [494, 174, 394, 49], 3)?;
    add(USAGE, label, "", plain, [494, 229, 394, 23], 3)?;
    add(
        VOICE,
        button,
        "Voice panel",
        WS_TABSTOP,
        [494, 257, 121, 31],
        3,
    )?;
    add(ARM, button, "Allow mic once", check, [627, 257, 145, 31], 3)?;
    add(MIC, button, "Listen", WS_TABSTOP, [775, 257, 113, 31], 1)?;
    add(
        HOLD,
        button,
        "Hold to talk",
        WS_TABSTOP,
        [494, 295, 121, 31],
        3,
    )?;
    add(
        CLOUD,
        button,
        "OpenAI audio · may charge",
        check,
        [627, 295, 261, 31],
        3,
    )?;
    add(
        SHARE,
        button,
        "Review continuous sharing",
        WS_TABSTOP | WS_DISABLED,
        [494, 333, 249, 32],
        3,
    )?;
    add(
        REVOKE,
        button,
        "Revoke / Stop",
        WS_TABSTOP,
        [750, 333, 138, 32],
        3,
    )?;
    add(7, label, "QUEUE / คิวงาน", normal, [494, 384, 128, 24], 1)?;
    add(
        QUEUE,
        w!("LISTBOX"),
        "",
        WS_TABSTOP | WS_BORDER | WS_VSCROLL | WINDOW_STYLE(LBS_NOINTEGRALHEIGHT as _),
        [494, 411, 394, 77],
        3,
    )?;
    for (id, name, x, width) in [
        (ADD, "+ Task", 494, 69),
        (UP, "Up", 568, 48),
        (LOAD, "Edit", 621, 54),
        (REMOVE, "Remove", 680, 78),
        (SWITCH, "Switch / load", 763, 125),
    ] {
        add(id, button, name, WS_TABSTOP, [x, 495, width, 31], 3)?;
    }
    add(
        9,
        label,
        "GUIDANCE   /   ภาพชี้แนะ",
        normal,
        [494, 545, 260, 23],
        1,
    )?;
    add(
        CLEAR_MARKS,
        button,
        "Clear marks",
        WS_TABSTOP,
        [759, 539, 129, 31],
        3,
    )?;
    add(
        SLOT,
        button,
        "Main mark ›",
        WS_TABSTOP,
        [494, 577, 131, 31],
        3,
    )?;
    add(
        HIDE_MARK,
        button,
        "Hide / show",
        WS_TABSTOP,
        [633, 577, 120, 31],
        3,
    )?;
    add(
        DELETE_MARK,
        button,
        "Remove mark",
        WS_TABSTOP,
        [760, 577, 128, 31],
        3,
    )?;
    add(
        10,
        label,
        "Esc stops • Right-click tray icon to revoke",
        normal,
        [494, 620, 394, 23],
        3,
    )?;

    add(
        6,
        label,
        "API key   /   Windows Credential Manager",
        normal,
        [494, 260, 394, 22],
        1,
    )?;
    add(
        KEY,
        w!("EDIT"),
        "",
        edit | WINDOW_STYLE(ES_PASSWORD as _),
        [494, 286, 197, 29],
        0,
    )?;
    for (id, name, x, y, width) in [
        (STORE, "Set key", 697, 285, 90),
        (DELETE, "Delete", 793, 285, 95),
        (SAVE, "Save model", 494, 321, 193),
        (CONNECT, "Test connection", 694, 321, 194),
        (TEST_TEXT, "Test text", 494, 357, 126),
        (TEST_STREAM, "Test stream", 626, 357, 128),
        (TEST_IMAGE, "Test vision", 760, 357, 128),
        (HOT, "Ctrl Alt O", 494, 612, 174),
        (STOP_KEY, "Stop · Ctrl Alt End", 675, 612, 213),
    ] {
        add(id, button, name, WS_TABSTOP, [x, y, width, 30], 3)?;
    }
    add(
        11,
        label,
        "Pre-action delay • Model speed unchanged",
        normal,
        [494, 401, 394, 23],
        3,
    )?;
    add(SPEED, w!("COMBOBOX"), "", combo, [494, 429, 165, 160], 3)?;
    add(
        POINTER,
        button,
        "Show Orbit marker",
        check,
        [674, 426, 214, 29],
        3,
    )?;
    add(
        12,
        label,
        "Panel colors   /   Text size",
        normal,
        [494, 464, 394, 22],
        1,
    )?;
    add(PALETTE, w!("COMBOBOX"), "", combo, [494, 491, 193, 150], 3)?;
    add(
        FONT_SIZE,
        w!("COMBOBOX"),
        "",
        combo,
        [695, 491, 193, 150],
        3,
    )?;
    add(
        13,
        label,
        "Mark color, weight & opacity   /   Position",
        normal,
        [494, 522, 394, 22],
        3,
    )?;
    add(
        MARK_STYLE,
        w!("COMBOBOX"),
        "",
        combo,
        [494, 551, 235, 170],
        3,
    )?;
    add(
        ANCHOR,
        button,
        "Move panel",
        WS_TABSTOP,
        [737, 548, 151, 30],
        3,
    )?;
    add(
        8,
        label,
        "Shortcuts   /   click to change",
        normal,
        [494, 584, 394, 22],
        1,
    )?;
    let mut ui = Ui {
        view: View::default(),
        live: None,
        session: 0,
        muted: false,
        settings: false,
        voice_panel: false,
        ending: false,
        anchor: 0,
        share: ShareRequest::default(),
        share_pending: false,
        recent_status: String::new(),
        partial: String::new(),
        last_tick: None,
        appearance: Appearance::default(),
        slot: 0,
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
            &[
                "Local · เครื่อง",
                "Ask · ถาม",
                "Inspect · ดู",
                "Guide · ชี้",
                "Act · ทำ",
            ][..],
        ),
        (SPEED, &["Deliberate", "Balanced", "Fast"][..]),
        (PALETTE, &["Mist · Navy", "Ink · White", "Sand · Black"][..]),
        (
            MARK_STYLE,
            &["Gold · 4px · 90%", "Teal · 6px · 100%", "Pink · 3px · 70%"][..],
        ),
        (FONT_SIZE, &["Standard", "Larger text", "Small text"][..]),
    ] {
        for name in names {
            let s = wide(name);
            ui.msg(id, CB_ADDSTRING, 0, s.as_ptr() as _);
        }
        ui.msg(id, CB_SETCURSEL, 0, 0);
    }
    ui.msg(SPEED, CB_SETCURSEL, 1, 0);
    ui.msg(POINTER, BM_SETCHECK, 1, 0);
    ui.text(USAGE, "Usage & cost unknown until reported in result");
    let saved = Choice::load().unwrap_or(Choice {
        fast: false,
        low: false,
        service: Service::OpenAI,
        model: String::new(),
    });
    ui.apply(&saved);
    ui.refresh();
    let mut tray = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: w,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: orbit_icon(instance, true),
        ..Default::default()
    };
    for (a, b) in tray
        .szTip
        .iter_mut()
        .zip(wide("Orbit • Open panel / right-click to Stop"))
    {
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
    ui.panel(false);
    let _ = ShowWindow(w, SW_SHOWNORMAL);
    let _ = SetFocus(Some(ui.control(EDIT)));
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.message == WM_HOTKEY {
            ui.event(m.wParam.0 as i32)
        } else if m.message == WM_KEYDOWN && m.wParam.0 == 27 {
            ui.event(STOP)
        } else if m.hwnd == w
            && m.message == EVENT
            && matches!(m.wParam.0 as i32, RESCALE | FONT_SIZE)
        {
            if m.wParam.0 == RESCALE as usize {
                if ui.active.is_some() {
                    ui.event(STOP)
                }
                SCALE.set((m.lParam.0 as i32).clamp(48, 768));
            }
            let fresh = create_fonts(ui.font_delta());
            for &(id, index) in &font_index {
                ui.msg(id, WM_SETFONT, fresh[index].0 as _, 1);
            }
            for f in fonts {
                let _ = DeleteObject(f.into());
            }
            fonts = fresh;
            ui.panel(ui.compact);
        } else if m.hwnd == w && m.message == EVENT {
            if prompt_current(m.wParam.0 as i32, m.lParam.0, PROMPT.get()) {
                ui.event(m.wParam.0 as i32);
            }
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
    let _ = POLL_LIVE.set(super::core_ui::poll);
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

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    fn one_preview_pixel_masks_all_source_pixels_it_covers() {
        let mut f = ScreenFrame {
            width: 11,
            height: 5,
            media_type: "image/bgra".into(),
            bytes: vec![99; 220],
        };
        mask_preview(&mut f, (4, 2), (3, 1), (3, 1));
        for (i, px) in f.bytes.as_chunks::<4>().0.iter().enumerate() {
            let canary = i % 11 >= 8 && i / 11 >= 2;
            assert_eq!(*px, if canary { [0; 4] } else { [99; 4] });
        }
    }
}

#[cfg(test)]
#[test]
fn keyboard_masks_reject_partial_or_unbounded_coordinates() {
    assert_eq!(parse_mask("6 2 1 0", 7, 3), Some([1, 0, 7, 3]));
    for invalid in [
        "6 2",
        "0 -1 1 0",
        "7 2 1 0",
        "6 3 1 0",
        "0 0 3 2 1",
        "4294967295 0 0 0",
    ] {
        assert_eq!(parse_mask(invalid, 7, 3), None);
    }
}

#[cfg(test)]
#[test]
fn stale_prompt_controls_do_not_authorize_another_frame() {
    assert!(!prompt_current(ALLOW, 3, 5));
    assert!(!prompt_current(APPLY_MASK, 3, 5));
    assert!(prompt_current(STOP, 3, 5));
    assert!(prompt_current(DENY, 5, 5));
}
