//! Setup and the command bar are independent HWNDs. No view can send desktop input.
//! Commands are posted to the owner pump, never handled through reentrant borrows.
use super::*;
use crate::desktop::core_audio::{Conversation, Turn};
use crate::desktop::{
    command::{self, Intent, Origin},
    control::Window,
    core_live::{self, Capability, Lane},
    services,
};
use orbit_desktop::job::JobId;
use std::time::Duration;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER, ODS_FOCUS, ODS_SELECTED};
mod drag;
mod glass;
mod motion;
use motion::{Motion, Transition};

use services::catalog::{self, Catalog};
const LANGUAGE: i32 = 225;
const ENV_SOURCE: i32 = 228;
const VAULT_SOURCE: i32 = 229;
const ACCESS: i32 = 219;
const ADD: i32 = 220;
const SELECTED: i32 = 230;
const FULL: i32 = 221;
const ASK: i32 = 222;
const REVOKE: i32 = 223;
const FETCH: i32 = 216;
const FILTER: i32 = 217;
const KEY_CHANGED: i32 = 218;
const SETTINGS: i32 = 200;
const FORGET: i32 = 202;
const TEXT_ONLY: i32 = 203;
const STREAM: i32 = 204;
const PROCESSING: i32 = 234;
const EFFORT: i32 = 233;
const LAST: i32 = 205;
const CLEAR: i32 = 206;
const EXIT: i32 = 207;

const READ_ALOUD: i32 = 209;
const SHARE_DESKTOP: i32 = 231;
const SAMPLE: i32 = 210;
const REPOSITION: i32 = 211;
const HINT: i32 = 212;
const RESUME: i32 = 215;
const TITLE: i32 = 214;
const MINIMIZE: i32 = 226;
const RESTORED: i32 = 227;
const ACCENT: COLORREF = COLORREF(0x715123);
const PAPER: COLORREF = COLORREF(0xffffff);
const INK: COLORREF = COLORREF(0x382619);
const SOFT: COLORREF = COLORREF(0xf8f4ee);
const PILL: COLORREF = COLORREF(0xdcd9d6);
const OVERHANG: i32 = 6;
const EXIT_SIZE: i32 = 20;
const HOVER_DELAY: Duration = Duration::from_millis(160);
thread_local! {
    static WAS_MINIMIZED:Cell<bool>=const{Cell::new(false)};
    static COMPACT:Cell<bool>=const{Cell::new(false)};
    static WHY:Cell<&'static str>=const{Cell::new("Focus a supported window, then press Ctrl+Alt+O.")};
    static CANDIDATE:RefCell<Option<Window>>=const{RefCell::new(None)};
    static PRESS:Cell<Option<(i32,isize)>>=const{Cell::new(None)};
    static BAR_HWND:Cell<HWND>=Cell::new(HWND::default());
}
fn remember() {
    let w = foreground();
    if w.0 != 0 && owner(w) != unsafe { GetCurrentProcessId() } {
        let bound = Window::bind();
        if let Err(e) = bound.as_ref() {
            WHY.set(e);
            if candidate().is_some_and(|prior| prior.root == w && prior.pid == owner(w)) {
                return;
            }
        }
        CANDIDATE.replace(bound.ok());
    }
}
fn candidate() -> Option<Window> {
    CANDIDATE.with_borrow(Clone::clone)
}
fn control(w: HWND, n: i32) -> HWND {
    unsafe { GetDlgItem(Some(w), n).unwrap_or_default() }
}
fn send(w: HWND, n: i32, m: u32, k: usize, l: isize) -> isize {
    unsafe { SendMessageW(control(w, n), m, Some(WPARAM(k)), Some(LPARAM(l))).0 }
}
fn text(w: HWND, n: i32, s: &str) {
    unsafe {
        let _ = SetWindowTextW(control(w, n), PCWSTR(wide(s).as_ptr()));
    }
}
fn get(w: HWND, n: i32) -> String {
    let h = control(w, n);
    let mut buf = vec![0; 8194];
    let k = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..k as usize])
}
fn show(w: HWND, n: i32, on: bool) {
    unsafe {
        let _ = ShowWindow(control(w, n), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
fn enable(w: HWND, n: i32, on: bool) {
    unsafe {
        let _ = EnableWindow(control(w, n), on);
    }
}
fn checked(w: HWND, n: i32) -> bool {
    send(w, n, BM_GETCHECK, 0, 0) == 1
}
unsafe fn post(w: HWND, n: i32) {
    let _ = PostMessageW(Some(w), EVENT, WPARAM(n as _), LPARAM(PROMPT.get()));
}

unsafe fn paint_button(d: &DRAWITEMSTRUCT) {
    let h = d.hwndItem;
    let dc = d.hDC;
    let n = d.CtlID as i32;
    let primary = matches!(n, RUN | ALLOW | FULL);
    let bg = if d.itemState.0 & ODS_SELECTED.0 != 0 {
        COLORREF(0xf0e4db)
    } else if n == EXIT {
        COLORREF(0xe6e5e3)
    } else if n == MIC && COMPACT.get() {
        PILL
    } else if n == STOP {
        COLORREF(0xf2eafe)
    } else if primary {
        ACCENT
    } else {
        SOFT
    };
    let r = d.rcItem;
    let brush = CreateSolidBrush(bg);
    let old = SelectObject(dc, brush.into());
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    if n == EXIT || n == MIC && COMPACT.get() {
        let _ = FillRect(dc, &r, brush);
    } else {
        let _ = RoundRect(dc, 0, 0, r.right + 1, r.bottom + 1, px(16), px(16));
    }
    SelectObject(dc, pen);
    SelectObject(dc, old);
    let _ = DeleteObject(brush.into());
    let mut buf = [0; 80];
    // Keep the native button name readable by accessibility clients.
    let len = if n == EXIT {
        buf[0] = '×' as u16;
        1
    } else {
        GetWindowTextW(h, &mut buf)
    };
    let f = SendMessageW(h, WM_GETFONT, None, None);
    let old = SelectObject(dc, HGDIOBJ(f.0 as _));
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(
        dc,
        if n == STOP {
            COLORREF(0x3237ad)
        } else if n == EXIT || n == MIC && COMPACT.get() {
            COLORREF(0x484442)
        } else if primary && !(d.itemState.0 & ODS_SELECTED.0 != 0) {
            PAPER
        } else {
            INK
        },
    );
    let mut label_rect = r;
    if n == EXIT {
        label_rect.top -= px(2);
        label_rect.bottom -= px(2);
    }
    DrawTextW(
        dc,
        &mut buf[..len as usize],
        &mut label_rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    if d.itemState.0 & ODS_FOCUS.0 != 0 {
        let _ = DrawFocusRect(dc, &r);
    }
}
unsafe extern "system" fn hint(
    h: HWND,
    m: u32,
    k: WPARAM,
    l: LPARAM,
    field: usize,
    configured: usize,
) -> LRESULT {
    use windows::Win32::UI::Shell::DefSubclassProc;
    let composer = field == EDIT as usize;
    if composer && m == WM_LBUTTONDOWN {
        let b = BAR_HWND.get();
        // Keep native text selection whenever there is a draft.
        if GetWindowTextLengthW(h) == 0 && drag::begin(b, h, l) {
            return LRESULT(0);
        }
        if GetForegroundWindow() != b {
            if !ACTIVE.get() {
                remember()
            }
            let _ = SetForegroundWindow(b);
        }
        let _ = SetFocus(Some(h));
    }
    let result = DefSubclassProc(h, m, k, l);
    if !composer && matches!(m, WM_SETFOCUS | WM_KILLFOCUS) {
        let _ = InvalidateRect(Some(h), None, true);
    }
    if matches!(m, WM_PAINT | WM_PRINTCLIENT) && GetWindowTextLengthW(h) == 0 && GetFocus() != h {
        let dc = if m == WM_PAINT {
            GetDC(Some(h))
        } else {
            HDC(k.0 as _)
        };
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let f = SendMessageW(h, WM_GETFONT, None, None);
        let old = SelectObject(dc, HGDIOBJ(f.0 as _));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(
            dc,
            if composer {
                COLORREF(0x504d4b)
            } else {
                COLORREF(0x836855)
            },
        );
        let cue = match field as i32 {
            MODEL => "Enter or find a model",
            KEY if configured != 0 => "Saved key · type to replace",
            KEY => "Enter API key",
            _ => "Control computer",
        };
        let mut placeholder: Vec<_> = cue.encode_utf16().collect();
        DrawTextW(dc, &mut placeholder, &mut r, DT_SINGLELINE | DT_VCENTER);
        SelectObject(dc, old);
        if m == WM_PAINT {
            ReleaseDC(Some(h), dc);
        }
    }
    result
}
unsafe extern "system" fn window(w: HWND, m: u32, k: WPARAM, l: LPARAM) -> LRESULT {
    let bar = w == BAR_HWND.get();
    if bar && drag::handle(w, m, k, l) {
        return LRESULT(1);
    }
    match m {
        WM_CLOSE => post(w, EXIT),
        WM_SYSCOMMAND if bar && k.0 as u32 & 0xfff0 == SC_MINIMIZE => {
            if !ACTIVE.get() {
                post(w, MINIMIZE);
            }
        }
        WM_SIZE if bar => {
            let minimized = k.0 as u32 == SIZE_MINIMIZED;
            if WAS_MINIMIZED.replace(minimized) && !minimized {
                post(w, RESTORED);
            }
            return DefWindowProcW(w, m, k, l);
        }
        WM_SETFOCUS if bar => {
            let _ = SetFocus(Some(control(w, EDIT)));
        }
        WM_CONTEXTMENU if bar && HWND(k.0 as _) == w => post(w, PREFS),
        WM_COMMAND
            if !bar && k.0 & 65535 == MODEL as usize && k.0 >> 16 == CBN_EDITCHANGE as usize =>
        {
            post(w, FILTER)
        }
        WM_COMMAND if !bar && k.0 & 65535 == KEY as usize && k.0 >> 16 == EN_CHANGE as usize => {
            post(w, KEY_CHANGED)
        }
        WM_COMMAND if k.0 >> 16 == 0 || (k.0 >> 16 == 1 && k.0 & 65535 == SERVICE as usize) => {
            post(w, (k.0 & 65535) as _)
        }
        WM_DRAWITEM if l.0 != 0 => {
            let item = &*(l.0 as *const DRAWITEMSTRUCT);
            if bar {
                paint_button(item);
            } else {
                glass::button(item);
            }
            return LRESULT(1);
        }
        WM_ERASEBKGND if !bar => {
            glass::background(w, HDC(k.0 as _));
            return LRESULT(1);
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN if !bar && GetDlgCtrlID(HWND(l.0 as _)) != KEY => {
            return glass::label(w, HWND(l.0 as _), HDC(k.0 as _));
        }
        WM_ERASEBKGND if bar && COMPACT.get() => {
            let dc = HDC(k.0 as _);
            let mut r = RECT::default();
            let _ = GetClientRect(w, &mut r);
            SetDCBrushColor(dc, PILL);
            FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
            return LRESULT(1);
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => {
            let dc = HDC(k.0 as _);
            let n = GetDlgCtrlID(HWND(l.0 as _));
            let bg = if bar && COMPACT.get() {
                PILL
            } else if !bar && matches!(n, KEY | MODEL) {
                glass::FIELD
            } else {
                PAPER
            };
            SetTextColor(
                dc,
                if matches!(n, TITLE | HINT | STATUS) {
                    ACCENT
                } else {
                    INK
                },
            );
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return LRESULT(GetStockObject(DC_BRUSH).0 as _);
        }
        WM_MOUSEACTIVATE if bar => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let h = WindowFromPoint(p);
            let n = GetDlgCtrlID(h);
            if n == EDIT || n == CONTEXT {
                if !ACTIVE.get() {
                    remember();
                }
                return LRESULT(MA_NOACTIVATE as _);
            }
            if matches!(
                n,
                ALLOW
                    | DENY
                    | CLOSE
                    | EXIT
                    | MIC
                    | STOP
                    | SAMPLE
                    | SHARE_DESKTOP
                    | ACCESS
                    | REVOKE
                    | ADD
                    | FULL
                    | SELECTED
                    | ASK
            ) && IsWindowEnabled(h).as_bool()
            {
                if matches!(n, MIC | ACCESS) && !ACTIVE.get() {
                    remember()
                }
                if (l.0 >> 16) as u32 == WM_LBUTTONDOWN {
                    PRESS.set(Some((n, PROMPT.get())));
                    SetCapture(w);
                }
                return LRESULT(MA_NOACTIVATEANDEAT as _);
            }
            return LRESULT(MA_NOACTIVATE as _);
        }
        WM_LBUTTONUP if bar && PRESS.get().is_some() => {
            let (n, stamp) = PRESS.take().unwrap();
            let _ = ReleaseCapture();
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok()
                && WindowFromPoint(pt) == control(w, n)
                && stamp == PROMPT.get()
            {
                post(w, n)
            }
        }
        WM_CAPTURECHANGED if bar => {
            PRESS.set(None);
        }
        WM_ACTIVATE if bar && k.0 & 65535 != 0 && l.0 != 0 && !ACTIVE.get() => {
            if candidate().is_some_and(|c| c.root.0 != l.0 as u64) {
                WHY.set("Focus changed before Orbit activated.");
                CANDIDATE.replace(None);
            }
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => post(w, REPOSITION),
        TRAY if l.0 as u32 == WM_LBUTTONUP => post(w, RECALL),
        TRAY if l.0 as u32 == WM_RBUTTONUP => post(w, PREFS),
        WM_LBUTTONDOWN | WM_LBUTTONUP if bar && PREVIEW.with_borrow(Option::is_some) => {
            let x = l.0 as i16 as i32 - px(24);
            let y = (l.0 >> 16) as i16 as i32 - px(250);
            PREVIEW.with_borrow_mut(|v| {
                let f = v.as_mut().unwrap();
                let size = preview_size(f);
                if m == WM_LBUTTONDOWN {
                    MASK.set(
                        ((0..size.0).contains(&x) && (0..size.1).contains(&y)).then_some((x, y)),
                    );
                    if MASK.get().is_some() {
                        SetCapture(w);
                    }
                } else if let Some(a) = MASK.take() {
                    let _ = ReleaseCapture();
                    let mask =
                        mask_preview(f, size, a, (x.clamp(0, size.0 - 1), y.clamp(0, size.1 - 1)));
                    MASKS.with_borrow_mut(|m| {
                        if m.len() < 128 {
                            m.push(mask)
                        }
                    });
                    PAINTED.set(false);
                    let _ = InvalidateRect(Some(w), None, true);
                }
            });
        }
        WM_PAINT if bar => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            PREVIEW.with_borrow(|v| {
                if let Some(f) = v {
                    let (a, b) = preview_size(f);
                    let info = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as _,
                            biWidth: f.width as _,
                            biHeight: -(f.height as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    if StretchDIBits(
                        dc,
                        px(24),
                        px(250),
                        a,
                        b,
                        0,
                        0,
                        f.width as _,
                        f.height as _,
                        Some(f.bytes.as_ptr().cast()),
                        &info,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    ) > 0
                    {
                        PAINTED.set(true);
                    }
                }
            });
            let _ = EndPaint(w, &ps);
        }
        _ => return DefWindowProcW(w, m, k, l),
    }
    LRESULT(0)
}

struct Part {
    h: HWND,
    rect: [i32; 4],
    font: usize,
}
struct Surface {
    w: HWND,
    parts: Vec<Part>,
    fonts: [HFONT; 5],
    dpi: i32,
    hover_since: Option<Instant>,
}
impl Surface {
    // Only the visible pill and badge participate in hit testing. The empty
    // space around the badge belongs to the application underneath.
    unsafe fn shape(&self, badge: bool) {
        let mut r = RECT::default();
        if GetClientRect(self.w, &mut r).is_err() {
            return;
        }
        let pad = px(OVERHANG);
        let radius = px(if COMPACT.get() { 36 } else { 28 });
        let region = CreateRoundRectRgn(0, pad, r.right - pad + 1, r.bottom + 1, radius, radius);
        if badge {
            let size = px(EXIT_SIZE);
            let circle = CreateEllipticRgn(r.right - size, 0, r.right, size);
            CombineRgn(Some(region), Some(region), Some(circle), RGN_OR);
            let _ = DeleteObject(circle.into());
        }
        if SetWindowRgn(self.w, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }

    unsafe fn hover(&mut self) {
        let mut pt = POINT::default();
        let over =
            GetCursorPos(&mut pt).is_ok() && GetAncestor(WindowFromPoint(pt), GA_ROOT) == self.w;
        let reveal = if over {
            self.hover_since.get_or_insert_with(Instant::now).elapsed() >= HOVER_DELAY
        } else {
            self.hover_since = None;
            false
        };
        let button = control(self.w, EXIT);
        if IsWindowVisible(button).as_bool() != reveal {
            if !reveal && GetFocus() == button {
                let _ = SetFocus(Some(control(self.w, EDIT)));
            }
            self.shape(reveal);
            show(self.w, EXIT, reveal);
        }
    }

    unsafe fn new(instance: HINSTANCE, bar: bool) -> Fallible<Self> {
        let (name, style, ex) = if bar {
            (
                w!("Orbit · Command Bar"),
                WS_POPUP | WS_MINIMIZEBOX,
                WS_EX_APPWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            )
        } else {
            (
                w!("Orbit · Model Setup"),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                WS_EX_APPWINDOW | WS_EX_LAYERED,
            )
        };
        let w = CreateWindowExW(
            ex,
            w!("OrbitProduct"),
            name,
            style | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|_| "Could not create Orbit window.")?;
        SetLayeredWindowAttributes(w, COLORREF(0), 255, LWA_ALPHA)
            .map_err(|_| "Cannot initialize Orbit window opacity.")?;
        for (kind, small) in [(ICON_SMALL, true), (ICON_BIG, false)] {
            let icon = orbit_icon(instance, small);
            SendMessageW(
                w,
                WM_SETICON,
                Some(WPARAM(kind as _)),
                Some(LPARAM(icon.0 as _)),
            );
        }
        let mut parts = vec![];
        let mut add = |id: i32,
                       c: PCWSTR,
                       label: &str,
                       style: u32,
                       rect: [i32; 4],
                       font: usize|
         -> Fallible<()> {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                c,
                PCWSTR(wide(label).as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                0,
                0,
                10,
                10,
                Some(w),
                Some(HMENU(id as _)),
                Some(instance),
                None,
            )
            .map_err(|_| "Could not create control.")?;
            parts.push(Part { h, rect, font });
            Ok(())
        };
        let tab = WS_TABSTOP.0;
        let button = tab | BS_OWNERDRAW as u32;
        let field = tab | ES_AUTOHSCROLL as u32;
        if bar {
            BAR_HWND.set(w);
            add(EDIT, w!("EDIT"), "", field, [16, 13, 0, 22], 4)?;
            add(MIC, w!("BUTTON"), "\u{e720}", button, [0, 10, 28, 28], 3)?;
            add(STOP, w!("BUTTON"), "Stop", button, [0, 11, 58, 28], 1)?;
            add(
                224,
                w!("STATIC"),
                "Full Permission",
                0,
                [20, 44, 124, 20],
                1,
            )?;
            add(ACCESS, w!("BUTTON"), "Access", button, [207, 5, 69, 32], 1)?;
            add(REVOKE, w!("BUTTON"), "Revoke", button, [356, 5, 76, 32], 1)?;
            add(
                ADD,
                w!("BUTTON"),
                "Add window",
                button,
                [18, 202, 110, 34],
                1,
            )?;
            add(
                ASK,
                w!("BUTTON"),
                "Ask Every Time",
                button,
                [134, 202, 123, 34],
                1,
            )?;
            add(
                SELECTED,
                w!("BUTTON"),
                "Selected Windows",
                button,
                [136, 248, 160, 32],
                1,
            )?;
            add(
                FULL,
                w!("BUTTON"),
                "Give Full Permission",
                button,
                [263, 202, 170, 34],
                1,
            )?;
            add(
                EXIT,
                w!("BUTTON"),
                "Exit Orbit",
                button,
                [0, 0, EXIT_SIZE, EXIT_SIZE],
                0,
            )?;
            show(w, EXIT, false);
            add(STATUS, w!("STATIC"), "", 0, [20, 44, 320, 22], 1)?;
            add(
                CONTEXT,
                w!("EDIT"),
                "",
                tab | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
                [20, 72, 410, 116],
                0,
            )?;
            add(
                HINT,
                w!("STATIC"),
                "Drag over private areas to mask them. Check the preview.",
                0,
                [24, 216, 444, 32],
                1,
            )?;
            add(DENY, w!("BUTTON"), "Deny", button, [310, 202, 74, 34], 1)?;
            add(ALLOW, w!("BUTTON"), "Allow", button, [390, 202, 86, 34], 1)?;
            add(
                SHARE_DESKTOP,
                w!("BUTTON"),
                "Share across apps",
                button,
                [146, 202, 155, 34],
                1,
            )?;
            add(
                SAMPLE,
                w!("BUTTON"),
                "This window",
                button,
                [14, 202, 126, 34],
                1,
            )?;
            add(CLOSE, w!("BUTTON"), "Done", button, [304, 202, 126, 34], 1)?;
            send(
                w,
                EDIT,
                EM_SETCUEBANNER,
                1,
                w!("Control computer").as_ptr() as _,
            );
            let _ = windows::Win32::UI::Shell::SetWindowSubclass(
                control(w, EDIT),
                Some(hint),
                EDIT as usize,
                0,
            );
            send(w, EDIT, 0xc5, 4097, 0);
        } else {
            glass::caption(w);
            add(
                glass::BRAND,
                w!("STATIC"),
                "O R B I T",
                0,
                [44, 18, 140, 19],
                1,
            )?;
            add(TITLE, w!("STATIC"), "Model setup", 0, [42, 36, 260, 45], 2)?;
            add(10, w!("STATIC"), "Provider", 0, [44, 112, 330, 21], 1)?;
            add(
                SERVICE,
                w!("COMBOBOX"),
                "",
                tab | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32,
                [44, 136, 376, 220],
                0,
            )?;
            add(11, w!("STATIC"), "Model ID", 0, [44, 185, 220, 21], 1)?;
            add(
                MODEL,
                w!("COMBOBOX"),
                "",
                tab | WS_VSCROLL.0 | CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32,
                [44, 209, 238, 232],
                0,
            )?;
            add(
                FETCH,
                w!("BUTTON"),
                "Fetch Models",
                button,
                [292, 209, 128, 38],
                1,
            )?;
            add(HINT, w!("STATIC"), "", 0, [46, 254, 374, 23], 4)?;
            add(
                12,
                w!("STATIC"),
                "API key · Windows Credential Manager",
                0,
                [44, 290, 376, 21],
                1,
            )?;
            add(
                ENV_SOURCE,
                w!("BUTTON"),
                "OPENAI_API_KEY",
                tab | WS_GROUP.0 | BS_RADIOBUTTON as u32,
                [44, 282, 185, 30],
                1,
            )?;
            add(
                VAULT_SOURCE,
                w!("BUTTON"),
                "Enter / saved key",
                tab | BS_RADIOBUTTON as u32,
                [236, 282, 184, 30],
                1,
            )?;
            add(
                13,
                w!("STATIC"),
                "Using the Windows environment variable.",
                0,
                [46, 325, 374, 26],
                4,
            )?;
            add(
                KEY,
                w!("EDIT"),
                "",
                field | ES_PASSWORD as u32,
                [56, 326, 248, 22],
                0,
            )?;
            add(
                FORGET,
                w!("BUTTON"),
                "Forget",
                button,
                [326, 318, 94, 38],
                1,
            )?;
            add(
                TEXT_ONLY,
                w!("BUTTON"),
                "Text only",
                tab | BS_AUTOCHECKBOX as u32,
                [44, 370, 150, 28],
                1,
            )?;
            add(
                STREAM,
                w!("BUTTON"),
                "Check streaming",
                tab | BS_AUTOCHECKBOX as u32,
                [236, 370, 184, 28],
                1,
            )?;
            for (id, x, items) in [
                (PROCESSING, 44, ["Standard", "Fast Mode · 2×"]),
                (EFFORT, 236, ["Default effort", "Low effort · Terra"]),
            ] {
                add(
                    id,
                    w!("COMBOBOX"),
                    "",
                    tab | CBS_DROPDOWNLIST as u32,
                    [x, 400, 184, 100],
                    0,
                )?;
                for item in items {
                    send(w, id, CB_ADDSTRING, 0, wide(item).as_ptr() as _);
                }
                send(w, id, CB_SETCURSEL, 0, 0);
            }
            add(STATUS, w!("STATIC"), "", 0, [44, 435, 376, 62], 4)?;
            add(RUN, w!("BUTTON"), "Launch", button, [44, 498, 376, 46], 1)?;
            add(DENY, w!("BUTTON"), "Decline", button, [44, 498, 120, 46], 1)?;
            add(
                ALLOW,
                w!("BUTTON"),
                "Allow checks",
                button,
                [174, 498, 246, 46],
                1,
            )?;
            add(STOP, w!("BUTTON"), "Cancel", button, [44, 498, 376, 46], 1)?;
            glass::style_selectors(w)?;
            for s in [
                "OpenAI",
                "Anthropic",
                "Ollama · local",
                "OpenCode Go · metadata only",
            ] {
                send(w, SERVICE, CB_ADDSTRING, 0, wide(s).as_ptr() as _);
            }
        }
        Ok(Self {
            w,
            parts,
            fonts: [HFONT::default(); 5],
            dpi: 0,
            hover_since: None,
        })
    }
    unsafe fn place(&mut self, display: HWND, width: i32, height: i32, busy: bool) {
        let bar = self.w == BAR_HWND.get();
        let mon = MonitorFromWindow(display, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return;
        }
        let mut x = 0;
        let mut y = 0;
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let dpi = if x == 0 { GetDpiForSystem() } else { x } as i32;
        let scale = if bar {
            dpi
        } else {
            glass::fit(dpi, info.rcWork)
        };
        SCALE.set(scale);
        if self.dpi != scale {
            let fonts = [
                font(16, 400),
                font(14, 600),
                font(32, 600),
                CreateFontW(
                    -px(14),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    w!("Segoe Fluent Icons"),
                ),
                font(14, 400),
            ];
            for part in &self.parts {
                SendMessageW(
                    part.h,
                    WM_SETFONT,
                    Some(WPARAM(fonts[part.font].0 as _)),
                    Some(LPARAM(1)),
                );
            }
            for f in self.fonts {
                if !f.0.is_null() {
                    let _ = DeleteObject(f.into());
                }
            }
            self.fonts = fonts;
            self.dpi = scale;
            if !bar {
                glass::prepare();
            }
        }
        let r = info.rcWork;
        let mut bounds = RECT {
            right: px(width),
            bottom: px(height),
            ..Default::default()
        };
        if !bar {
            let _ = AdjustWindowRectExForDpi(
                &mut bounds,
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                false,
                WINDOW_EX_STYLE(0),
                dpi as _,
            );
        }
        let (a, b) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        let top = if bar {
            r.top + px(12)
        } else {
            r.top + (r.bottom - r.top - b) / 2
        };
        let left = if bar {
            drag::place(r, a)
        } else {
            r.left + (r.right - r.left - a) / 2
        };
        let _ = SetWindowPos(
            self.w,
            if bar { Some(HWND_TOPMOST) } else { None },
            left,
            top,
            a,
            b,
            SWP_NOACTIVATE
                | if bar {
                    SET_WINDOW_POS_FLAGS(0)
                } else {
                    SWP_NOZORDER
                },
        );
        if bar {
            COMPACT.set(height == 42);
            self.shape(IsWindowVisible(control(self.w, EXIT)).as_bool());
        }
        let full = bar && coordinator().full();
        for p in &self.parts {
            let id = GetDlgCtrlID(p.h);
            let mut rect = p.rect;
            if bar {
                match id {
                    EXIT => {
                        let size = px(EXIT_SIZE);
                        let _ = SetWindowPos(
                            p.h,
                            Some(HWND_TOP),
                            a - size,
                            0,
                            size,
                            size,
                            SWP_NOACTIVATE,
                        );
                        let clip = CreateEllipticRgn(0, 0, size, size);
                        if SetWindowRgn(p.h, Some(clip), true) == 0 {
                            let _ = DeleteObject(clip.into());
                        }
                        continue;
                    }
                    STOP => rect[0] = width - if full { 166 } else { 82 },
                    REVOKE => rect[0] = width - 100,
                    MIC => {
                        rect[0] = width
                            - if full {
                                202
                            } else if busy {
                                118
                            } else {
                                46
                            }
                    }
                    EDIT => {
                        rect[2] = if height == 42 {
                            182
                        } else {
                            width
                                - if full {
                                    224
                                } else if busy {
                                    140
                                } else {
                                    68
                                }
                        }
                    }
                    STATUS => {
                        if full {
                            rect[0] = 144;
                        }
                        rect[2] = width - rect[0] - 16;
                    }
                    CONTEXT if height == 340 => rect[3] = 166,
                    ADD | FULL | ASK if height == 340 => rect[1] = 290,
                    _ => (),
                }
                if height != 520 && id == DENY {
                    rect[0] = 218;
                }
                if height != 520 && id == ALLOW {
                    rect[0] = 310;
                }
                if height > 300 && matches!(id, ALLOW | DENY | SAMPLE | SHARE_DESKTOP) {
                    rect[1] = 466
                }
            }
            let [x, y, a, b] = rect.map(px);
            let _ = MoveWindow(p.h, x, y, a, b, true);
        }
        if !bar {
            glass::align_fields(self.w);
        }
        let _ = InvalidateRect(Some(self.w), None, true);
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.w);
            for f in self.fonts {
                let _ = DeleteObject(f.into());
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Config {
    choice: Choice,
    text_only: bool,
    stream: bool,
}
impl Config {
    fn read(w: HWND) -> Self {
        let index = send(w, SERVICE, CB_GETCURSEL, 0, 0) as usize;
        Self {
            choice: Choice {
                fast: index == 0 && send(w, PROCESSING, CB_GETCURSEL, 0, 0) == 1,
                low: index == 0 && send(w, EFFORT, CB_GETCURSEL, 0, 0) == 1,
                service: SERVICES[index.min(SERVICES.len() - 1)],
                model: get(w, MODEL)
                    .split("  ·  ")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            },
            text_only: checked(w, TEXT_ONLY),
            stream: checked(w, STREAM),
        }
    }
    fn ready(&self) -> Ready {
        Ready {
            text: Some(self.choice.clone()),
            visual: (!self.text_only).then(|| self.choice.clone()),
        }
    }
    fn check(&self, ui: &JobUi, report: &std::sync::mpsc::SyncSender<String>) -> Fallible<()> {
        let mut usage = services::Usage::default();
        if let Err(e) = self.validate_capabilities(ui, report, &mut usage) {
            let _ = report.try_send(core_live::provider::usage_text(&usage));
            return Err(e);
        }
        ui.stop.check()?;
        services::LaunchPreferences {
            _legacy_offline: false,
            openai_environment: Some(Service::OpenAI.uses_environment()),
            text_only: self.text_only,
            stream: self.stream,
        }
        .persist()
    }
    fn validate_capabilities(
        &self,
        ui: &JobUi,
        report: &std::sync::mpsc::SyncSender<String>,
        usage: &mut services::Usage,
    ) -> Fallible<()> {
        let core = coordinator();
        let s = core.current()?;
        ui.stop.check()?;
        let c = &self.choice;
        let key = core_live::provider::key(c, s);
        let dest = core_live::provider::destination(c);
        let admit = |why: &str, to: &str| -> Fallible<()> {
            ui.stop.check()?;
            if core_live::provider::key(c, s) != key {
                return Err("Configuration changed. Launch again.");
            }
            core.admit(
                core.permit(s, Capability::Text, why, to)?,
                Lane::Provider,
                to,
            )
        };
        ui.status("Checking the selected model…")?;
        admit("metadata", c.service.endpoint(true))?;
        if services::launch_metadata(c, &ui.stop)? {
            core.record_probe(s, &key, Mode::Connection)?;
        } else {
            ui.status("List unavailable · testing the entered ID only")?;
        }
        if c.service == Service::Go {
            return Err("Metadata available. Go desktop inference requires service clearance.");
        }
        let mut timing = String::new();
        for mode in [Mode::TextProbe, Mode::StreamProbe, Mode::VisualProbe] {
            if (mode == Mode::VisualProbe && self.text_only)
                || (mode == Mode::StreamProbe && !self.stream)
            {
                continue;
            }
            ui.status(match mode {
                Mode::TextProbe => "Checking text…",
                Mode::StreamProbe => "Checking streaming…",
                _ => "Checking synthetic vision and structured actions…",
            })?;
            admit("synthetic readiness", &dest)?;
            let before = Instant::now();
            if mode == Mode::StreamProbe {
                usage.probe_stream(c, &ui.stop)?
            } else {
                services::measured_probe(usage, c, &ui.stop, mode == Mode::VisualProbe)?
            }
            timing.push_str(&format!("{mode:?} {} ms  ", before.elapsed().as_millis()));
            if mode == Mode::VisualProbe {
                ui.status("Checking a synthetic scroll proposal · no input")?;
                admit("synthetic action", &dest)?;
                let before = Instant::now();
                services::action_probe(
                    usage,
                    c,
                    &ui.stop,
                    c.terra() && self.stream && core.streaming(c),
                )?;
                timing.push_str(&format!(
                    "Scroll proposal {} ms  ",
                    before.elapsed().as_millis()
                ));
            }
            if core_live::provider::key(c, s) != key {
                return Err("Credential changed during checks. Please retry.");
            }
            core.record_probe(s, &key, mode)?;
        }
        ui.stop.check()?;
        let _ = report.send(format!(
            "Readiness · {} · synthetic checks only\r\n{timing}\r\nInput {} · output {}{}",
            c.model,
            usage
                .input_tokens
                .map_or_else(|| "unknown".into(), |n| n.to_string()),
            usage
                .output_tokens
                .map_or_else(|| "unknown".into(), |n| n.to_string()),
            core_live::provider::usage_text(usage)
        ));
        c.persist()
    }
}
enum Job {
    Discover(Sender<Catalog>),
    Readiness,
    Voice(Sender<Conversation>),
    Task(String),
    Playback(String),
}
struct Running {
    root: StopToken,
    rx: Receiver<Message>,
    worker: JoinHandle<Outcome>,
    guidance: Guidance,
    voice: Option<Receiver<Conversation>>,
    utterance: Receiver<String>,
    reply: Option<Sender<Decision>>,
    stopping: Option<Instant>,
    play: bool,
    target: Option<Window>,
    goal: String,
    stream: String,
    sharing: bool,
}
struct App {
    conversation: Option<Conversation>,
    voice_cleanup: Option<JoinHandle<bool>>,
    interrupted: bool,
    prior_goal: String,
    result_until: Option<Instant>,
    language: voice::AsrLanguage,
    picking: bool,
    credential: catalog::Key,
    catalog: Catalog,
    discovery: Option<Receiver<Catalog>>,
    motion: Option<Motion>,
    setup: Surface,
    bar: Surface,
    display: HWND,
    config: Config,
    launched: bool,
    locked: bool,
    emergency: crate::desktop::emergency::Emergency,
    active: Option<Running>,
    seq: u64,
    after: Option<i32>,
    next: Option<String>,
    last: String,
    verified: String,
    recheck: Option<(String, Option<Window>)>,
    speech: bool,
    paused: Option<String>,
    recall: bool,
    stop_key: &'static str,
    done: bool,
    confirm: bool,
    confirmed_choice: Option<Config>,
}
impl App {
    fn fill(&self, query: &str, open: bool) {
        let w = self.setup.w;
        let pos = send(w, MODEL, CB_GETEDITSEL, 0, 0);
        send(w, MODEL, CB_RESETCONTENT, 0, 0);
        for name in self.catalog.filter(if open { query } else { "" }) {
            send(w, MODEL, CB_ADDSTRING, 0, wide(name).as_ptr() as _);
        }
        text(w, MODEL, query);
        if open {
            let count = send(w, MODEL, CB_GETCOUNT, 0, 0);
            send(w, MODEL, CB_SHOWDROPDOWN, usize::from(count > 0), 0);
            text(w, MODEL, query);
            send(w, MODEL, CB_SETEDITSEL, 0, pos);
        }
    }
    fn clear_catalog(&mut self) {
        let model = Config::read(self.setup.w).choice.model;
        self.catalog = Catalog::default();
        self.fill(&model, false);
        text(self.setup.w, FETCH, "Fetch Models");
    }
    fn discover(&mut self) -> Fallible<()> {
        if self.launched || self.active.is_some() || self.confirm || self.locked {
            return Ok(());
        }
        let w = self.setup.w;
        let cfg = Config::read(w);
        self.clear_catalog();
        let service = cfg.choice.service;
        self.check_credential(service)?;
        if matches!(service, Service::OpenAI | Service::Anthropic) {
            let key = get(w, KEY);
            text(w, KEY, "");
            if !key.is_empty() {
                service.store(key)?;
                self.credential = catalog::Key::current(service);
            }
            service.check_source()?;
            if !service.configured() {
                return Err("Enter an API key to fetch this catalog.");
            }
        }
        let (tx, rx) = channel();
        self.config = cfg;
        self.start(Job::Discover(tx), Mode::Connection, None, None)?;
        self.discovery = Some(rx);
        self.setup("Fetching model catalog… No inference.");
        Ok(())
    }
    fn cancel_motion(&mut self) {
        if let Some(motion) = self.motion.take() {
            unsafe {
                let _ = KillTimer(Some(self.setup.w), 2);
                motion.reset();
            }
        }
    }
    fn animate(&mut self, kind: Transition) {
        self.cancel_motion();
        let w = if self.launched {
            self.bar.w
        } else {
            self.setup.w
        };
        unsafe {
            self.motion = Motion::begin(w, kind);
            if self.motion.is_some() && SetTimer(Some(self.setup.w), 2, 16, None) != 0 {
                return;
            }
        }
        self.complete_motion(kind);
    }
    fn complete_motion(&mut self, kind: Transition) {
        match kind {
            Transition::Exit => {
                // Keep the last frame transparent until the window is destroyed.
                self.done = true;
                return;
            }
            Transition::Minimize if self.active.is_none() => unsafe {
                // Restore the final coordinates while transparent so the shell
                // does not remember the slide offset as the normal position.
                if let Some(m) = &self.motion {
                    m.restore_position();
                }
                let _ = ShowWindow(self.bar.w, SW_MINIMIZE);
            },
            _ => (),
        }
        self.cancel_motion();
    }
    fn advance_motion(&mut self) {
        if let Some(motion) = &self.motion {
            if !unsafe { motion.frame() } {
                self.complete_motion(motion.kind);
            }
        }
    }
    fn setup(&mut self, status: &str) {
        let w = self.setup.w;
        let cfg = Config::read(w);
        let service = cfg.choice.service;
        let env = service.uses_environment();
        let vault = service != Service::Ollama && !env;
        let busy = self.active.is_some();
        let enabled = !self.confirm && !busy && !self.locked;
        let openai = service == Service::OpenAI;
        for (button, selected) in [(ENV_SOURCE, env), (VAULT_SOURCE, !env)] {
            show(w, button, openai);
            enable(w, button, openai && enabled);
            send(w, button, BM_SETCHECK, selected as usize, 0);
        }
        show(w, 12, !openai && service != Service::Ollama);
        text(
            w,
            12,
            if vault && service.configured() {
                "API key · configured · type to replace"
            } else {
                "API key · Windows Credential Manager"
            },
        );
        show(w, 13, env || service == Service::Ollama);
        if service == Service::Ollama {
            text(w, 13, "Local connection · No API key required.");
        }
        if env {
            text(
                w,
                13,
                if service.configured() {
                    "Using the Windows environment variable."
                } else {
                    "Set OPENAI_API_KEY in Windows first."
                },
            );
        }
        for n in [KEY, FORGET] {
            show(w, n, vault)
        }
        for n in [TEXT_ONLY, STREAM] {
            show(w, n, service != Service::Go)
        }
        for id in [PROCESSING, EFFORT] {
            show(w, id, openai);
            enable(w, id, enabled && openai);
        }
        show(w, FETCH, true);
        for n in [SERVICE, MODEL, KEY, FORGET, TEXT_ONLY, STREAM, FETCH] {
            enable(w, n, enabled)
        }
        show(w, RUN, !busy && !self.confirm);
        enable(w, RUN, enabled);
        show(w, ALLOW, self.confirm);
        show(w, DENY, self.confirm);
        show(w, STOP, busy);
        text(w, HINT, service.endpoint(false));
        text(w, STATUS, status);
        unsafe {
            self.setup
                .place(self.display, glass::WIDTH, glass::HEIGHT, busy);
        }
    }
    fn select(&mut self, saved: Option<Choice>) {
        let w = self.setup.w;
        text(w, KEY, "");
        self.clear_catalog();
        send(
            w,
            PROCESSING,
            CB_SETCURSEL,
            usize::from(saved.as_ref().is_some_and(|c| c.fast)),
            0,
        );
        send(
            w,
            EFFORT,
            CB_SETCURSEL,
            usize::from(saved.as_ref().is_some_and(|c| c.low)),
            0,
        );
        text(w, MODEL, &saved.map(|c| c.model).unwrap_or_default());
        let service = Config::read(w).choice.service;
        self.credential = catalog::Key::current(service);
        let note = match service {
            Service::Ollama => {
                "Local endpoints can forward data. Launch asks before synthetic checks."
            }
            Service::Go => "Catalog only. Desktop inference unavailable.",
            Service::OpenAI if service.uses_environment() => {
                "Fetch Models or type an ID. Launch asks before sending test requests."
            }
            _ => {
                let configured = service.configured();
                unsafe {
                    let _ = windows::Win32::UI::Shell::SetWindowSubclass(
                        control(w, KEY),
                        Some(hint),
                        KEY as usize,
                        configured as usize,
                    );
                }
                if service == Service::OpenAI {
                    if configured {
                        "Saved key available. Leave blank to reuse it. Fetch or Launch saves a replacement to Windows."
                    } else {
                        "Enter an API key. Fetch or Launch saves it in Windows Credential Manager."
                    }
                } else {
                    "Fetch or Launch saves a new key to Windows. Type to filter or enter an ID. Checks need approval."
                }
            }
        };
        self.setup(note);
    }
    fn check_credential(&mut self, service: Service) -> Fallible<()> {
        let current = catalog::Key::current(service);
        if current != self.credential {
            self.credential = current;
            self.clear_catalog();
            text(self.setup.w, KEY, "");
            return Err("Credential changed. Review the source, then try again.");
        }
        Ok(())
    }
    fn launch(&mut self, approved: bool) -> Fallible<()> {
        if self.active.is_some() || self.launched || self.locked || self.confirm != approved {
            return Ok(());
        }
        let w = self.setup.w;
        self.confirm = false;
        let cfg = Config::read(w);
        let c = &cfg.choice;
        if approved && self.confirmed_choice.take().as_ref() != Some(&cfg) {
            return Err("Processing settings changed. Review the cost and launch again.");
        }
        self.check_credential(c.service)?;
        if self.catalog.len() > 0 && !self.catalog.matches(&catalog::Key::current(c.service)) {
            self.clear_catalog();
            return Err("Credential changed. Review the ID or fetch again.");
        }
        if (c.fast || c.low) && !c.terra() {
            return Err("Fast Mode and reasoning selection require OpenAI GPT-6.1 Terra. Use Standard and default reasoning.");
        }
        if !c.valid() {
            return Err("Enter a supported model ID for this provider.");
        }
        if c.service != Service::Ollama {
            let key = get(w, KEY);
            text(w, KEY, "");
            if !key.is_empty() {
                if approved {
                    return Err("Key changed. Enter it again and review the cost before launch.");
                }
                self.clear_catalog();
                c.service.store(key)?;
                self.credential = catalog::Key::current(c.service);
            }
            c.service.check_source()?;
            if !c.service.configured() {
                return Err("Enter an API key and launch again.");
            }
        }
        if !approved {
            self.confirmed_choice = Some(cfg.clone());
            self.confirm = true;
            let calls = 1 + 2 * u8::from(!cfg.text_only) + u8::from(cfg.stream);
            let price = if c.fast {
                "Fast Mode · 2× Standard for checks and tasks."
            } else {
                "Paid checks and tasks possible."
            };
            let notice = format!("{price} Metadata + {calls} synthetic checks. No screen/audio. No Orbit spending cap.");
            self.setup(if c.service == Service::Go {
                "Allow one catalog request? No inference."
            } else {
                &notice
            });
            return Ok(());
        }
        coordinator().new_session()?;
        self.config = cfg;
        self.start(Job::Readiness, Mode::Connection, None, None)?;
        self.setup("Checking model…");
        Ok(())
    }
    fn access(&mut self, add: bool) -> Fallible<()> {
        let core = coordinator();
        if self.active.is_some() || !self.launched {
            return Ok(());
        }
        let mut selected = core.windows();
        if add {
            remember();
            let t = candidate().ok_or(WHY.get())?;
            if !self.restore(&t) {
                return Err("Refocus the intended window before adding it.");
            }
            crate::desktop::core_native::desktop(&t, &StopToken::default())?;
            selected.retain(|v| v.root != t.root);
            selected.push(t);
            core.select_windows(selected.clone(), false)?;
        }
        self.picking = true;
        let b = self.bar.w;
        let mut summary=String::from("Give Full Permission · all ordinary desktop windows, including apps opened later this session. Local reads, switches and reversible actions only. Sharing, charges and mic need separate consent. No credentials, sends, payments or elevation.\r\nFor Selected Windows, focus each app and use Add window.\r\n");
        for (i, t) in selected.iter().enumerate() {
            summary.push_str(&format!(
                "{} · {}   PID {}   window {:X}\r\n",
                i + 1,
                t.path.rsplit('\\').next().unwrap_or("?"),
                t.pid,
                t.root.0
            ));
        }
        text(
            b,
            STATUS,
            if core.desktop_wide() {
                "Full Permission"
            } else if core.full() {
                "Selected Windows"
            } else {
                "Ask Every Time"
            },
        );
        text(b, CONTEXT, &summary);
        enable(b, SELECTED, !selected.is_empty());
        self.layout(true);
        Ok(())
    }
    fn layout(&mut self, card: bool) {
        if !card || self.active.is_some() {
            self.picking = false;
        }
        let full = coordinator().full();
        self.cancel_motion();
        let b = self.bar.w;
        let live = self.conversation.is_some();
        let busy = self.active.is_some() || live || self.voice_cleanup.is_some();
        text(b, MIC, if live { "\u{e71a}" } else { "\u{e720}" });
        if live && !card && self.active.is_none() {
            text(b, STATUS, "Listening · local mic on")
        }
        if self.voice_cleanup.is_some() {
            text(b, STATUS, "Closing microphone…")
        }
        let ask = self.active.as_ref().is_some_and(|p| p.reply.is_some());
        let img = PREVIEW.with_borrow(Option::is_some);
        let (a, h) = if card {
            if self.picking {
                (450, 340)
            } else if img {
                (492, 520)
            } else {
                (450, 252)
            }
        } else if busy {
            (if full { 450 } else { 360 }, 74)
        } else if full {
            (450, 74)
        } else {
            (322 + OVERHANG, 36 + OVERHANG)
        };
        unsafe { self.bar.place(self.display, a, h, busy) }
        show(b, STOP, busy || full);
        show(b, REVOKE, full);
        show(b, ACCESS, !card && !busy && !full);

        for n in [ADD, FULL, ASK, SELECTED] {
            show(b, n, self.picking);
        }
        text(
            b,
            224,
            if coordinator().desktop_wide() {
                "Full Permission"
            } else {
                "Selected Windows"
            },
        );
        show(b, 224, full && !self.picking);
        show(b, STATUS, card || busy);
        show(b, CONTEXT, card);
        show(b, HINT, img && card);
        show(
            b,
            SAMPLE,
            img && card && ask && get(b, CONTEXT).contains("Sample up to"),
        );
        show(
            b,
            SHARE_DESKTOP,
            img && card
                && ask
                && coordinator().desktop_wide()
                && get(b, CONTEXT).contains("Share across apps"),
        );
        text(b, ALLOW, if img { "Once" } else { "Allow" });
        show(b, ALLOW, card && ask);
        show(b, DENY, card && ask);
        show(
            b,
            CLOSE,
            card && !ask && self.active.is_none() && !self.picking,
        );
        enable(b, MIC, !self.locked && self.voice_cleanup.is_none());
        enable(b, EDIT, !self.locked);
        unsafe {
            if !IsWindowVisible(b).as_bool() {
                self.animate(Transition::Show);
            }
            let _ = ShowWindow(b, SW_SHOWNOACTIVATE);
        }
    }
    fn result(&mut self, msg: &str) {
        self.picking = false;
        self.result_until = Some(Instant::now() + Duration::from_secs(14));
        self.last = msg.into();
        text(self.bar.w, STATUS, "Orbit  ·  Result");
        text(self.bar.w, CONTEXT, msg);
        self.layout(true);
    }
    fn start(
        &mut self,
        job: Job,
        mode: Mode,
        target: Option<Window>,
        voice: Option<Receiver<Conversation>>,
    ) -> Fallible<()> {
        if self.active.is_some() || self.locked || self.voice_cleanup.is_some() {
            return Err("Waiting for confirmed cleanup.");
        }
        if self.launched && self.credential != catalog::Key::current(self.config.choice.service) {
            coordinator().revoke();
            self.clear_catalog();
            return Err("Credential changed. Reopen Settings and Launch again.");
        }
        let root = StopToken::default();
        if !self.emergency.arm(root.clone()) {
            return Err("Pending Stop. Try again.");
        }
        self.seq += 1;
        let (out, rx) = channel();
        let config = self.config.clone();
        let orbit = id(if self.launched {
            self.bar.w
        } else {
            self.setup.w
        });
        let ui = JobUi {
            orbit,
            stop: root.clone(),
            number: self.seq,
            out,
            request: Request {
                mode,
                choice: config.choice.clone(),
                ready: config.ready(),
                previous: None,
                origin: Some(Origin {
                    window: target.clone(),
                    context: if matches!(&job, Job::Task(_)) {
                        self.prior_goal.clone()
                    } else {
                        String::new()
                    },
                    plan: matches!(&job,Job::Task(s) if mode!=Mode::Local&&!config.text_only&&command::needs_plan(command::route(s),s)),
                    language: self.language,
                }),
            },
        };
        let guidance = Guidance::new(orbit, Appearance::default());
        let bridge = guidance.clone();
        let play = matches!(job, Job::Playback(_));
        let goal = if let Job::Task(ref s) = job {
            s.clone()
        } else {
            String::new()
        };
        let (speech, utterance) = sync_channel(1);
        let expected = self.credential.clone();
        let worker = std::thread::spawn(move || {
            if expected != catalog::Key::current(config.choice.service) {
                return Outcome {
                    text: "Credential changed. Review Settings.".into(),
                    safe: true,
                };
            }
            bridge.install();
            let core = coordinator();
            match job {
                Job::Task(s) => work(ui, s),
                Job::Voice(tx) => crate::desktop::core_audio::conversation(&ui, tx),
                other => {
                    if let Err(e) = core.begin(JobId(ui.number), ui.stop.clone()) {
                        return Outcome {
                            text: e.into(),
                            safe: core.snapshot().0.is_none(),
                        };
                    }
                    let res = match other {
                        Job::Discover(tx) => (|| {
                            let dest = config.choice.service.endpoint(true);
                            core.admit(
                                core.permit(
                                    core.current()?,
                                    Capability::Text,
                                    "catalog only",
                                    dest,
                                )?,
                                Lane::Provider,
                                dest,
                            )?;
                            let list = catalog::fetch(Some(config.choice.service), &ui.stop)?;
                            tx.send(list).map_err(|_| "Setup closed")
                        })(),
                        Job::Readiness => config.check(&ui, &speech),
                        Job::Playback(s) => {
                            use windows::Win32::System::Com::*;
                            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                                Err("Speech unavailable.")
                            } else {
                                let r = voice::speak(&s, &ui.stop);
                                unsafe { CoUninitialize() };
                                r
                            }
                        }
                        _ => unreachable!(),
                    };
                    let safe = core.finish(res != Err("Playback cleanup unconfirmed"), res.is_ok());
                    Outcome {
                        text: res.err().unwrap_or_default().into(),
                        safe,
                    }
                }
            }
        });
        self.active = Some(Running {
            root,
            rx,
            worker,
            guidance,
            voice,
            utterance,
            reply: None,
            stopping: None,
            play,
            target,
            goal,
            stream: String::new(),
            sharing: false,
        });
        ACTIVE.set(true);
        if self.launched {
            text(
                self.bar.w,
                STATUS,
                if play {
                    "Speaking · microphone interrupts"
                } else {
                    "Thinking…"
                },
            );
            self.layout(false);
        }
        Ok(())
    }
    fn submit(&mut self, raw: String) -> Fallible<()> {
        let entered = Instant::now();
        let s = raw.replace("\r\n", "\n");
        let mut goal = s.trim_start().to_owned();
        let mut intent = command::route(&goal);
        if intent == Intent::Correct {
            goal = command::correction(&goal).unwrap_or("").to_owned();
            intent = command::route(&goal);
        }
        if intent == Intent::Stop {
            self.stop();
            return Ok(());
        }
        if self.active.is_some() {
            if self.conversation.is_some() {
                if let Some(p) = self.active.as_mut() {
                    p.root.request_stop();
                }
                self.interrupted = true;
                self.invalidate();
            } else {
                self.stop();
            }
            self.next = Some(goal);
            return Ok(());
        }
        match intent {
            Intent::Clear => {
                self.prior_goal.clear();
                self.last.clear();
                self.verified.clear();
                self.recheck = None;
                self.layout(false);
                return Ok(());
            }
            Intent::Recheck => {
                let (read, source) = self
                    .recheck
                    .as_ref()
                    .ok_or("Which window or value should I check?")?;
                if source.is_some() && source != &candidate() {
                    return Err("Target changed. Specify the new task and window.");
                }
                goal = read.clone();
                intent = command::route(&goal);
            }
            Intent::Recall => {
                let v = self.verified.clone();
                if v.is_empty() {
                    return Err("No verified result in this session.");
                }
                self.result(&v);
                return Ok(());
            }
            _ => (),
        }
        let plan = !self.config.text_only && command::needs_plan(intent, &goal);
        let mode = if plan {
            // Planning needs visual readiness and a candidate, never input authority.
            Mode::Inspect
        } else {
            command::mode(intent)?
        };
        if self.config.text_only && mode != Mode::Answer {
            return Err("Text only. Open Settings to check vision and actions first.");
        }
        crate::desktop::perf::begin(self.seq + 1, entered, &self.config.choice);
        text(self.bar.w, STATUS, "Thinking…");
        unsafe {
            self.bar.place(
                self.display,
                if coordinator().full() { 450 } else { 360 },
                74,
                true,
            );
            show(self.bar.w, STATUS, true);
            let _ = UpdateWindow(self.bar.w);
            let _ = UpdateWindow(control(self.bar.w, STATUS));
        }
        crate::desktop::perf::elapsed("ack", entered);
        let target = if mode != Mode::Answer && (!plan || candidate().is_some()) {
            let t = candidate().ok_or(WHY.get())?;
            if !self.restore(&t) {
                return Err("Original target changed. Refocus the intended window.");
            }
            Some(t)
        } else {
            None
        };
        self.start(Job::Task(goal), mode, target, None)
    }
    fn restore(&self, t: &Window) -> bool {
        if foreground() == id(self.bar.w) || foreground() == id(self.setup.w) {
            unsafe {
                let _ = SetForegroundWindow(handle(t.root));
            }
        }
        // Activation crosses input queues. Never reactivate a second time.
        for _ in 0..10 {
            if t.current(&StopToken::default()).is_ok() {
                return true;
            }
            if foreground().0 != 0
                && ![id(self.bar.w), id(self.setup.w), t.root].contains(&foreground())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        false
    }
    fn invalidate(&mut self) {
        PROMPT.set(PROMPT.get().wrapping_add(1));
        PREVIEW.replace(None);
        PAINTED.set(false);
        MASK.set(None);
        MASKS.with_borrow_mut(Vec::clear);
        if let Some(p) = &mut self.active {
            p.reply = None;
        }
        text(self.bar.w, CONTEXT, "");
    }
    fn stop_voice(&mut self) {
        if let Some(c) = self.conversation.take() {
            c.token().request_stop();
            self.speech = false;
            self.voice_cleanup = Some(std::thread::spawn(move || c.shutdown()));
        }
    }
    fn stop(&mut self) {
        self.stop_voice();
        self.prior_goal.clear();
        self.interrupted = false;
        coordinator().stop();
        if self.after == Some(MIC) {
            self.after = None
        }
        self.next = None;
        self.paused = None;
        if let Some(p) = &mut self.active {
            p.root.request_stop();
            coordinator().stop();
            p.stopping.get_or_insert_with(Instant::now);
            self.invalidate();
            if self.launched {
                self.layout(false);
                text(self.bar.w, STATUS, "Stopping · waiting for cleanup…")
            } else {
                self.setup("Cancelling…")
            }
        } else if self.launched {
            text(self.bar.w, CONTEXT, "");
            self.layout(false)
        }
    }

    fn finish(&mut self) -> Fallible<()> {
        if self.emergency.poll(true) {
            self.stop()
        }
        self.invalidate();
        let p = self.active.take().unwrap();
        let outcome = p.worker.join().unwrap_or(Outcome {
            text: "Worker failed.".into(),
            safe: false,
        });
        ACTIVE.set(false);
        if !outcome.safe || !p.guidance.released() {
            self.stop_voice();
            self.locked = true;
            self.after = None;
            self.next = None;
            return Err("Cleanup unconfirmed. Work locked. Check devices and partial effects.");
        }
        let (timing, usage) = crate::desktop::perf::finish();
        let mut t = outcome.text;
        if coordinator().snapshot().1 != core_live::State::Completed
            && !usage.is_empty()
            && !t.contains(&usage)
        {
            t.push_str(&usage);
        }
        let discovery = self.discovery.take();
        if let Some(action) = self.after.take() {
            return self.event(action);
        }
        if !self.launched {
            if p.root.cancelled() {
                self.setup(&format!(
                    "Checks cancelled.{}",
                    p.utterance.try_recv().unwrap_or_default()
                ));
                return Ok(());
            }
            if !t.is_empty() {
                t.push_str(&p.utterance.try_recv().unwrap_or_default());
                self.setup(&t);
                return Ok(());
            }
            if self.credential != catalog::Key::current(self.config.choice.service) {
                self.clear_catalog();
                return Err("Credential changed. Review the source and try again.");
            }
            if let Some(rx) = discovery {
                let catalog = rx
                    .try_recv()
                    .map_err(|_| "No catalog. Try again or type an ID.")?;
                let cfg = Config::read(self.setup.w);
                if !catalog.matches(&catalog::Key::current(cfg.choice.service)) {
                    return Err("Provider changed. Fetch again.");
                }
                self.catalog = catalog;
                self.fill(&cfg.choice.model, false);
                text(self.setup.w, FETCH, "Refresh");
                self.setup(&format!("{} models · Type to filter or enter an ID. Launch checks capabilities separately.",self.catalog.len()));
                return Ok(());
            }
            self.last = p.utterance.try_recv().unwrap_or_default();
            self.launched = true;
            self.cancel_motion();
            if let Some(c) = candidate() {
                self.restore(&c);
            }
            unsafe {
                let _ = ShowWindow(self.setup.w, SW_HIDE);
            }
            self.layout(false);
            return Ok(());
        }
        if self.interrupted {
            self.interrupted = false;
            if t.contains("may have taken effect") {
                self.next = None;
                self.stop_voice();
                self.result(&t);
                return Ok(());
            }
            if let Some(goal) = self.next.take() {
                return self.submit(goal);
            }
            self.layout(false);
            text(self.bar.w, STATUS, "Interrupted · listening");
            return Ok(());
        }
        if p.stopping.is_some() || p.root.cancelled() {
            if let Some(s) = self.next.take() {
                if t.contains("may have taken effect") || t.contains("partial edit") {
                    text(self.bar.w, EDIT, &s);
                    return Err("Earlier edit uncertain. Check the document before resubmitting.");
                }
                return self.submit(s);
            }
            let status = if coordinator().snapshot().1 == core_live::State::UserTakeover {
                "Interrupted · user took control."
            } else if self.paused.is_some() {
                "Paused · Resume restores the draft only."
            } else {
                "Stopped · cleanup confirmed."
            };
            self.result(&format!(
                "{status} Check earlier edits or sends. They may remain.\r\n{t}"
            ));
            if !timing.is_empty() {
                self.last.push_str(&format!("\r\n{timing}"));
            }
        } else if p.play {
            let last = self.last.clone();
            self.result(if t.is_empty() { &last } else { &t });
        } else if let Some(voice) = p.voice {
            if let Ok(c) = voice.try_recv() {
                self.emergency.bind_voice(c.token());
                self.conversation = Some(c);
                self.speech = true;
                self.layout(false);
                text(self.bar.w, STATUS, "Listening · staged local speech");
                return Ok(());
            }
            self.result(&t)
        } else {
            let verified = (t.starts_with("Verified ")
                || matches!(
                    command::route(&p.goal),
                    Intent::Inspect | Intent::Display | Intent::Act
                ))
                && coordinator().snapshot().1 == core_live::State::Completed
                && (t.starts_with("Verified ")
                    || (t.starts_with("Primary monitor (only active display)")
                        && t.contains("Verified in Settings"))
                    || t.starts_with("Editor read-back"));
            if verified {
                self.verified = t
                    .split_once("\r\nModel interpretation")
                    .map_or_else(|| t.clone(), |(proof, _)| proof.to_owned());
                self.recheck = match command::route(&p.goal) {
                    Intent::Inspect => Some((p.goal.clone(), p.target.clone())),
                    Intent::Display => Some((p.goal.clone(), None)),
                    _ => None,
                };
            }
            let report = if command::route(&p.goal) == Intent::Answer
                && !t.starts_with("Verified")
                && (self.config.text_only || !command::needs_plan(Intent::Answer, &p.goal))
                && coordinator().snapshot().1 == core_live::State::Completed
            {
                format!("Model interpretation\r\n{t}")
            } else {
                t
            };
            if coordinator().snapshot().1 == core_live::State::Completed && !p.goal.is_empty() {
                self.prior_goal = p.goal.chars().take(360).collect();
            }
            self.result(&report);
            if !timing.is_empty() {
                self.last.push_str(&format!("\r\n{timing}"));
            }
            if self.speech && coordinator().snapshot().1 == core_live::State::Completed {
                if let Some(c) = self.conversation.as_mut() {
                    c.say(&report);
                    return Ok(());
                }
                self.start(Job::Playback(report), Mode::Local, None, None)?;
                text(self.bar.w, CONTEXT, &self.last);
                self.layout(true)
            }
        }
        Ok(())
    }
    fn tick(&mut self) -> Fallible<()> {
        if self
            .motion
            .as_ref()
            .is_some_and(|m| m.kind != Transition::Show)
        {
            return Ok(());
        }
        if self.voice_cleanup.as_ref().is_some_and(|t| t.is_finished()) {
            if !self.voice_cleanup.take().unwrap().join().unwrap_or(false) {
                self.locked = true;
                self.stop();
                return Err("Audio cleanup unconfirmed. Work locked.");
            }
            if self.active.is_none() {
                if let Some(n) = self.after.take() {
                    return self.event(n);
                }
            }
            if self.active.is_none() {
                self.layout(false);
            }
        }
        if self.launched
            && self.credential != catalog::Key::current(self.config.choice.service)
            && (self.conversation.is_some()
                || coordinator().full()
                || self.active.as_ref().is_some_and(|p| p.stopping.is_none()))
        {
            self.stop();
            return Err("Credential changed. Access revoked. Open Settings.");
        }
        if self.emergency.poll(false) {
            self.stop()
        }
        if let Some(turn) = self.conversation.as_mut().and_then(Conversation::poll) {
            let b = self.bar.w;
            match turn {
                Turn::Off(reason) => {
                    self.stop();
                    text(b, STATUS, reason);
                    self.result(reason);
                    return Ok(());
                }
                Turn::Interrupt => {
                    self.next = None;
                    if self.active.is_some() {
                        self.interrupted = true;
                        self.invalidate();
                    }
                    text(b, STATUS, "Listening · interrupted");
                }
                Turn::Draft(s) => text(b, STATUS, &format!("Listening · {s}")),
                Turn::Review(s) => {
                    text(b, EDIT, &s);
                    text(b, STATUS, "Unclear or overlapping speech · review draft");
                }
                Turn::Final(s) => {
                    if command::route(&s) == Intent::Stop {
                        self.stop();
                        return Ok(());
                    }
                    if self.active.is_some() {
                        self.next = Some(s);
                        self.interrupted = true;
                    } else {
                        remember();
                        return self.submit(s);
                    }
                }
            }
        }
        if self.launched {
            if self.active.is_none() && unsafe { IsIconic(self.bar.w).as_bool() } {
                return Ok(());
            }
            unsafe {
                drag::poll(self.bar.w);
                self.bar.hover();
            }
        }
        let Some(p) = self.active.as_mut() else {
            if self.launched {
                if self.result_until.is_some_and(|t| Instant::now() >= t)
                    && !self.picking
                    && unsafe { IsWindowVisible(control(self.bar.w, CLOSE)).as_bool() }
                    && foreground() != id(self.bar.w)
                {
                    self.result_until = None;
                    self.layout(false)
                }
                let h = unsafe { GetForegroundWindow() };
                if !h.0.is_null()
                    && owner(id(h)) != unsafe { GetCurrentProcessId() }
                    && (h != self.display
                        || candidate().is_none() && unsafe { GetTickCount64() } % 300 < 36)
                {
                    let moved = self.display != h;
                    self.display = h;
                    remember();
                    if !moved {
                        return Ok(());
                    }
                    if self.motion.is_none()
                        && (self.picking
                            || !unsafe { IsWindowVisible(control(self.bar.w, CLOSE)) }.as_bool())
                    {
                        self.layout(false)
                    }
                }
            }
            return Ok(());
        };
        if p.worker.is_finished() {
            return self.finish();
        }
        if let Some(time) = p.stopping {
            if time.elapsed() > Duration::from_secs(2) {
                text(
                    if self.launched {
                        self.bar.w
                    } else {
                        self.setup.w
                    },
                    STATUS,
                    "Stopping · cleanup unconfirmed. Work locked.",
                )
            }
            return Ok(());
        }
        let b = self.bar.w;
        let (stamp, _) = coordinator().snapshot();
        while let Some(e) = coordinator().poll() {
            if Some(e.stamp) != stamp || e.stamp.job.0 != self.seq {
                continue;
            }
            match e.event {
                core_live::Event::PartialTranscript(t) => {
                    text(b, STATUS, &format!("Listening · {t}"))
                }
                core_live::Event::TextDelta(t) => {
                    if p.stream.len() + t.len() <= 8192 {
                        p.stream.push_str(&t)
                    }
                    text(
                        b,
                        STATUS,
                        &p.stream
                            .chars()
                            .rev()
                            .take(42)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect::<String>(),
                    );
                }
                _ => (),
            }
        }
        while let Ok(m) = p.rx.try_recv() {
            match m {
                Message::Status(s) => {
                    if p.sharing && !s.starts_with("Sharing") {
                        text(b, STATUS, &format!("Sharing · {s}"))
                    } else {
                        text(if self.launched { b } else { self.setup.w }, STATUS, &s)
                    }
                }
                Message::Target(_) | Message::Verified(_) => (),
                Message::Ask {
                    prompt,
                    preview,
                    reply,
                } => {
                    PROMPT.set(PROMPT.get().wrapping_add(1));
                    PAINTED.set(false);
                    if preview.is_some() {
                        p.sharing = false;
                    }
                    PREVIEW.replace(preview);
                    p.reply = Some(reply);
                    if foreground() != id(b) {
                        if let Ok(current) = Window::bind() {
                            if p.target.is_none() || coordinator().bound_to(&current) {
                                p.target = Some(current);
                            }
                        }
                    }
                    text(
                        b,
                        STATUS,
                        if p.sharing {
                            "Sharing · Permission required"
                        } else {
                            "Permission required"
                        },
                    );
                    text(b, CONTEXT, &prompt);
                    self.layout(true);
                    break;
                }
            }
        }
        Ok(())
    }
    fn decide(&mut self, n: i32) -> Fallible<()> {
        if self.active.as_ref().is_none_or(|p| p.reply.is_none()) {
            return Ok(());
        }
        if n != DENY {
            if MASK.get().is_some() || PREVIEW.with_borrow(Option::is_some) && !PAINTED.get() {
                return Ok(());
            }
            if let Some(t) = self.active.as_ref().and_then(|p| p.target.as_ref()) {
                if !self.restore(t) {
                    self.stop();
                    return Ok(());
                }
            }
        }
        let response = if n == DENY {
            Decision::Deny
        } else if matches!(n, SAMPLE | SHARE_DESKTOP) {
            if n == SHARE_DESKTOP
                && (!coordinator().desktop_wide() || !MASKS.with_borrow(Vec::is_empty))
            {
                text(
                    self.bar.w,
                    HINT,
                    "Masks apply to this window only. Choose This window.",
                );
                return Ok(());
            }
            let Some(f) = PREVIEW.take() else {
                return Ok(());
            };
            self.active.as_mut().unwrap().sharing = true;
            if n == SHARE_DESKTOP {
                Decision::DesktopSample(f)
            } else {
                Decision::Sample(f)
            }
        } else {
            Decision::Allow(PREVIEW.take())
        };
        let reply = self.active.as_mut().unwrap().reply.take().unwrap();
        self.invalidate();
        text(
            self.bar.w,
            STATUS,
            if self.active.as_ref().is_some_and(|p| p.sharing) {
                "Sharing · checking permission"
            } else {
                "Checking permission…"
            },
        );
        self.layout(false);
        let _ = reply.send(response);
        Ok(())
    }
    fn event(&mut self, n: i32) -> Fallible<()> {
        if self
            .motion
            .as_ref()
            .is_some_and(|m| m.kind == Transition::Exit)
        {
            return Ok(());
        }
        let w = self.setup.w;
        let b = self.bar.w;
        match n {
            ACCESS => self.access(false)?,
            ADD if self.picking => self.access(true)?,
            ASK | FULL | SELECTED if self.picking && self.active.is_none() => {
                match n {
                    FULL => coordinator().grant_desktop()?,
                    SELECTED => coordinator().select_windows(coordinator().windows(), true)?,
                    _ => coordinator().select_windows(coordinator().windows(), false)?,
                }
                self.layout(false)
            }
            REVOKE if self.launched => {
                super::super::perf::event("revoke");
                coordinator().revoke();
                self.stop();
                if self.active.is_none() {
                    self.result("Access revoked · Ask Every Time.")
                }
            }
            MINIMIZE if self.launched && self.active.is_none() => {
                self.animate(Transition::Minimize)
            }
            RESTORED if self.launched && self.active.is_none() => self.animate(Transition::Show),
            STOP => {
                super::super::perf::event("stop");
                if self.confirm {
                    self.confirm = false;
                    self.setup("Checks declined.")
                } else {
                    self.stop()
                }
            }
            EXIT | SETTINGS | END => {
                if self.active.is_some() || self.paused.is_some() || !get(b, EDIT).is_empty() {
                    let ok = unsafe {
                        MessageBoxW(
                            Some(if self.launched { b } else { w }),
                            if n == EXIT {
                                w!("Exit Orbit and discard drafts? Active work will stop. Prior edits and sends may remain.")
                            } else {
                                w!("Stop work and discard drafts? Prior edits and sends may remain.")
                            },
                            w!("Orbit"),
                            MB_OKCANCEL | MB_DEFBUTTON2,
                        )
                    };
                    if ok != IDOK {
                        return Ok(());
                    }
                    text(b, EDIT, "");
                    if self.active.is_some() {
                        self.after = Some(n);
                        self.stop();
                        return Ok(());
                    }
                }
                self.stop_voice();
                if self.voice_cleanup.is_some() {
                    self.after = Some(n);
                    return Ok(());
                }
                if self.locked && n != EXIT {
                    return Err("Cleanup unconfirmed. Restart after manual recovery.");
                }
                if n == EXIT {
                    self.animate(Transition::Exit);
                    return Ok(());
                }
                self.cancel_motion();
                coordinator().new_session()?;
                self.launched = false;
                self.confirm = false;
                self.prior_goal.clear();
                self.last.clear();
                self.verified.clear();
                self.recheck = None;
                self.speech = false;
                self.paused = None;
                CANDIDATE.replace(None);
                self.invalidate();
                text(w, KEY, "");
                unsafe {
                    let _ = ShowWindow(b, SW_HIDE);
                }
                self.setup("Session ended. Launch to start again.");
                self.animate(Transition::Show);
                unsafe {
                    let _ = ShowWindow(w, SW_SHOWNORMAL);
                    let _ = SetForegroundWindow(w);
                }
            }
            PREFS => unsafe {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let menu = CreatePopupMenu().map_err(|_| "Menu unavailable.")?;
                let lang = format!(
                    "Speech language · {} (click to cycle)",
                    self.language.code()
                );
                let pace = format!("Action speed · {} ms", action_speed().delay_ms());
                for (cmd, label) in [
                    (RECALL, "Open Command Bar    Ctrl+Alt+O"),
                    (LAST, "Last result"),
                    (PAUSE, "Pause task"),
                    (RESUME, "Resume draft"),
                    (SPEED, &pace),
                    (CLEAR, "Clear context"),
                    (READ_ALOUD, "Read results aloud · Windows voice"),
                    (SETTINGS, "Settings"),
                    (STOP, "Stop"),
                    (ACCESS, "Computer access…"),
                    (REVOKE, "Revoke access"),
                    (LANGUAGE, &lang),
                    (END, "End Session"),
                    (EXIT, "Exit"),
                ] {
                    let flags = if cmd == READ_ALOUD && self.speech {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(menu, flags, cmd as _, PCWSTR(wide(label).as_ptr()));
                }
                let h = if self.launched { b } else { w };
                let _ = SetForegroundWindow(h);
                let which = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pt.x,
                    pt.y,
                    None,
                    h,
                    None,
                )
                .0;
                let _ = DestroyMenu(menu);
                if which != 0 {
                    post(h, which)
                }
            },
            RECALL => unsafe {
                if self.launched {
                    self.cancel_motion();
                    if IsIconic(b).as_bool() {
                        let _ = ShowWindow(b, SW_RESTORE);
                    }
                    if self.active.is_none() {
                        remember();
                        if let Some(t) = candidate() {
                            self.display = handle(t.root)
                        }
                        self.layout(false);
                    }
                    let _ = SetForegroundWindow(b);
                    let _ = SetFocus(Some(control(b, EDIT)));
                } else {
                    let _ = ShowWindow(w, SW_RESTORE);
                    let _ = SetForegroundWindow(w);
                }
            },
            REPOSITION => {
                if self.active.is_some() {
                    self.stop()
                }
                if self.launched {
                    self.layout(false)
                } else {
                    self.setup("Display changed. Check setup.")
                }
            }
            FETCH => self.discover()?,
            KEY_CHANGED if !self.launched && self.active.is_none() && self.catalog.len() > 0 => {
                self.clear_catalog()
            }
            FILTER if !self.launched && self.active.is_none() && self.catalog.len() > 0 => {
                if self
                    .catalog
                    .matches(&catalog::Key::current(Config::read(w).choice.service))
                {
                    self.fill(&get(w, MODEL), true);
                } else {
                    self.clear_catalog();
                }
            }
            ENV_SOURCE | VAULT_SOURCE
                if !self.launched && !self.confirm && self.active.is_none() && !self.locked =>
            {
                let choice = Config::read(w).choice;
                if choice.service == Service::OpenAI
                    && choice.service.uses_environment() != (n == ENV_SOURCE)
                {
                    services::choose_openai_source(Some(n == ENV_SOURCE));
                    self.select(Some(choice));
                }
            }
            SERVICE if !self.launched && !self.confirm && self.active.is_none() => {
                self.select(None)
            }
            FORGET if !self.launched && !self.confirm && self.active.is_none() => {
                if unsafe {
                    MessageBoxW(
                        Some(w),
                        w!("Remove this provider's stored key?"),
                        w!("Orbit"),
                        MB_OKCANCEL | MB_DEFBUTTON2,
                    )
                } == IDOK
                {
                    Config::read(w).choice.service.store(String::new())?;
                    self.select(None);
                }
            }
            RUN if !self.launched => self.launch(false)?,
            ALLOW if !self.launched => self.launch(true)?,
            DENY if !self.launched => {
                self.confirm = false;
                self.setup("Checks declined. Nothing sent.")
            }
            _ if !self.launched || self.locked => (),
            SPEED if self.active.is_none() => {
                let speed = cycle_speed();
                self.result(&format!("Action speed · {speed}. Model unchanged."));
            }
            PAUSE if self.active.is_some() => {
                let draft = self
                    .active
                    .as_ref()
                    .map(|p| p.goal.clone())
                    .filter(|s| !s.is_empty());
                self.stop();
                self.paused = draft;
            }
            RESUME if self.active.is_none() => {
                if let Some(s) = self.paused.take() {
                    text(b, EDIT, &s);
                    self.result("Review previous effects. Refocus the target before submitting again. Fresh permissions required.");
                }
            }
            LANGUAGE if self.active.is_none() && self.conversation.is_none() => {
                use voice::AsrLanguage::*;
                self.language = match self.language {
                    Auto => Thai,
                    Thai => English,
                    English => Auto,
                };
                self.result(&format!(
                    "Speech · {} · local staged whisper.cpp. Tap mic to start or interrupt.",
                    self.language.code()
                ));
            }
            READ_ALOUD => self.speech = !self.speech,
            ALLOW | DENY | SAMPLE | SHARE_DESKTOP => self.decide(n)?,
            EDIT => {
                let draft = get(b, EDIT);
                if !draft.trim().is_empty() {
                    text(b, EDIT, "");
                    self.paused = None;
                    self.submit(draft)?
                }
            }
            MIC => {
                if self.conversation.is_some() {
                    self.stop_voice();
                    self.layout(false)
                } else if self.active.is_some() {
                    self.stop();
                    self.after = Some(MIC)
                } else {
                    let (tx, rx) = channel();
                    self.start(Job::Voice(tx), Mode::Local, None, Some(rx))?;
                }
            }
            LAST if self.active.is_none() && !self.last.is_empty() => {
                self.result(&self.last.clone())
            }
            CLEAR if self.active.is_none() => self.submit("clear context".into())?,
            CLOSE if self.active.is_none() => {
                text(b, CONTEXT, "");
                self.layout(false);
            }
            _ => (),
        }
        Ok(())
    }
}
#[cfg(test)]
unsafe fn register_test_class(instance: HINSTANCE) {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| register_class(instance).unwrap());
}
unsafe fn register_class(instance: HINSTANCE) -> Fallible<()> {
    let class = WNDCLASSW {
        lpfnWndProc: Some(window),
        hIcon: orbit_icon(instance, false),
        lpszClassName: w!("OrbitProduct"),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err("Could not register Orbit windows.");
    }
    Ok(())
}
pub(super) unsafe fn run() -> Fallible<bool> {
    remember();
    let display = GetForegroundWindow();
    let instance: HINSTANCE = GetModuleHandleW(None).map_err(|_| "No module")?.into();
    register_class(instance)?;
    let setup = Surface::new(instance, false)?;
    let bar = Surface::new(instance, true)?;
    let w = setup.w;
    let b = bar.w;
    let emergency = crate::desktop::emergency::Emergency::new();
    let stop_key = if emergency.register(false) {
        "Ctrl+Alt+End"
    } else if emergency.register(true) {
        "Ctrl+Alt+Pause"
    } else {
        return Err("Both Stop shortcuts are in use. Free Ctrl+Alt+End and restart.");
    };
    let recall =
        RegisterHotKey(Some(w), RECALL, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x4f).is_ok();
    let mut tray = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: w,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: orbit_icon(instance, true),
        ..Default::default()
    };
    for (a, b) in tray.szTip.iter_mut().zip(wide(&format!(
        "Orbit · Stop {stop_key} · right-click for settings"
    ))) {
        *a = b
    }
    if !Shell_NotifyIconW(NIM_ADD, &tray).as_bool() {
        return Err("Tray unavailable. Restart Explorer and try again.");
    }
    let options = services::LaunchPreferences::load();
    services::choose_openai_source(options.openai_environment);
    let saved = Choice::load();
    send(w, TEXT_ONLY, BM_SETCHECK, options.text_only as usize, 0);
    send(w, STREAM, BM_SETCHECK, options.stream as usize, 0);
    let index = saved
        .as_ref()
        .and_then(|c| SERVICES.iter().position(|s| s == &c.service))
        .unwrap_or_default();
    send(w, SERVICE, CB_SETCURSEL, index, 0);
    let mut a = App {
        conversation: None,
        voice_cleanup: None,
        interrupted: false,
        prior_goal: String::new(),
        result_until: None,
        language: voice::AsrLanguage::Auto,
        picking: false,
        credential: catalog::Key::current(SERVICES[index]),
        catalog: Catalog::default(),
        discovery: None,
        motion: None,
        setup,
        bar,
        display,
        config: Config::read(w),
        launched: false,
        locked: false,
        emergency,
        active: None,
        seq: 0,
        after: None,
        next: None,
        last: String::new(),
        verified: String::new(),
        recheck: None,
        speech: false,
        paused: None,
        recall,
        stop_key,
        done: false,
        confirm: false,
        confirmed_choice: None,
    };
    a.select(saved);
    if !a.recall || a.stop_key != "Ctrl+Alt+End" {
        text(
            w,
            STATUS,
            &format!(
                "Use the tray to recall Orbit. Emergency Stop · {}",
                a.stop_key
            ),
        );
    }
    a.animate(Transition::Show);
    let _ = ShowWindow(w, SW_SHOWNORMAL);
    let _ = SetFocus(Some(control(w, SERVICE)));
    if SetTimer(Some(w), 1, 30, None) == 0 {
        return Err("Timer unavailable.");
    }
    let mut m = MSG::default();
    while !a.done && GetMessageW(&mut m, None, 0, 0).0 > 0 {
        let parent = if a.launched { b } else { w };
        let res = if m.message == WM_TIMER && m.hwnd == w && m.wParam.0 == 2 {
            a.advance_motion();
            Ok(())
        } else if m.message == WM_TIMER && m.hwnd == w {
            a.tick()
        } else if m.message == WM_HOTKEY {
            a.event(RECALL)
        } else if m.message == EVENT && (m.hwnd == w || m.hwnd == b) {
            let n = m.wParam.0 as i32;
            if matches!(n, ALLOW | DENY | SAMPLE | SHARE_DESKTOP) && m.lParam.0 != PROMPT.get() {
                continue;
            }
            a.event(n)
        } else if m.message == WM_KEYDOWN && m.wParam.0 == 27 {
            a.event(STOP)
        } else if m.message == WM_KEYDOWN && m.wParam.0 == 13 && m.lParam.0 & (1 << 30) == 0 {
            let id = GetDlgCtrlID(m.hwnd);
            if m.hwnd == control(b, EDIT) {
                a.event(EDIT)
            } else if !a.launched && send(w, MODEL, CB_GETDROPPEDSTATE, 0, 0) != 0 {
                send(w, MODEL, CB_SHOWDROPDOWN, 0, 0);
                Ok(())
            } else if matches!(
                id,
                ACCESS
                    | REVOKE
                    | FULL
                    | SELECTED
                    | ADD
                    | ASK
                    | FETCH
                    | RUN
                    | DENY
                    | ALLOW
                    | STOP
                    | CLOSE
                    | EXIT
                    | MIC
                    | SAMPLE
                    | SHARE_DESKTOP
            ) {
                a.event(id)
            } else if !a.launched && !a.confirm {
                a.event(RUN)
            } else {
                Ok(())
            }
        } else {
            if !IsDialogMessageW(parent, &m).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            Ok(())
        };
        if let Err(e) = res {
            if a.launched {
                a.result(e)
            } else {
                a.setup(e)
            }
        }
    }
    let _ = KillTimer(Some(w), 1);
    let _ = KillTimer(Some(w), 2);
    let _ = Shell_NotifyIconW(NIM_DELETE, &tray);
    let _ = UnregisterHotKey(Some(w), RECALL);
    Ok(false)
}
