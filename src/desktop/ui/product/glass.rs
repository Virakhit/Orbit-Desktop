//! Setup-only paint layer. Native controls retain keyboard, UIA and credential handling.
use super::*;
use windows::Win32::UI::Controls::{GetComboBoxInfo, COMBOBOXINFO};
use windows::Win32::{
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR},
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
};

pub(super) const WIDTH: i32 = 464;
pub(super) const HEIGHT: i32 = 584;
pub(super) const BRAND: i32 = 232;
pub(super) const FIELD: COLORREF = rgb(0xf9fbff);
const NAVY: COLORREF = rgb(0x152445);
const BLUE: COLORREF = rgb(0x3446b5);

const fn rgb(hex: u32) -> COLORREF {
    COLORREF(hex.swap_bytes() >> 8)
}

pub(super) unsafe fn caption(w: HWND) {
    let tint = rgb(0xe1ecff);
    let _ = DwmSetWindowAttribute(
        w,
        DWMWA_CAPTION_COLOR,
        (&raw const tint).cast(),
        size_of::<COLORREF>() as u32,
    );
}

pub(super) fn fit(dpi: i32, r: RECT) -> i32 {
    // Reserve the non-client area even on small displays with large text.
    let usable = r.bottom - r.top - 54 * dpi / 96;
    dpi.min(usable * 96 / HEIGHT)
        .min((r.right - r.left - 24) * 96 / WIDTH)
        .max(60)
}

type Color = [f32; 3];
const WHITE: Color = [255., 255., 255.];

fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn pixel(c: Color) -> u32 {
    u32::from_be_bytes([0, c[0] as u8, c[1] as u8, c[2] as u8])
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let dx = (x - w * 0.5).abs() - w * 0.5 + radius;
    let dy = (y - h * 0.5).abs() - h * 0.5 + radius;
    dx.max(dy).min(0.) + (dx.max(0.).powi(2) + dy.max(0.).powi(2)).sqrt() - radius
}

// A glass planet with a tilted ring. Everything is generated in local DIP
// coordinates. No sampling of desktop pixels or dependence on a wallpaper.
fn planet(mut c: Color, x: f32, y: f32) -> Color {
    let dx = x - 361.;
    let dy = y - 47.;
    let u = dx * 0.938 - dy * 0.347;
    let v = dy * 0.938 + dx * 0.347;
    let ring = ((u * 0.27).powi(2) + v * v).sqrt() - 18.;
    let d = (dx * dx + dy * dy).sqrt();
    if d < 35. {
        let light = ((dx + 13.).powi(2) + (dy + 18.).powi(2)).sqrt();
        let mut orb = blend([245., 254., 255.], [107., 107., 242.], light / 45.);
        orb = blend(orb, [74., 214., 253.], (dx - dy) / 47.);
        orb = blend(orb, [246., 175., 253.], (dy - dx) / 44.);
        orb = blend(orb, WHITE, ((d - 25.) / 9.).max(0.).powi(2));
        orb = blend(orb, WHITE, 1. - light / 12.);
        c = blend(c, orb, 34.5 - d);
    }
    if d > 34. || v > 0. {
        c = blend(c, [84., 94., 198.], (2.5 - (ring - 1.).abs()) * 0.16);
        c = blend(c, WHITE, 1.75 - ring.abs());
    }
    for (cx, cy, r) in [(305., 24., 4.), (422., 63., 6.), (285., 68., 2.5)] {
        let a = (x - cx).abs();
        let b = (y - cy).abs();
        c = blend(c, WHITE, r - a - b - a * b * 1.5);
    }
    c
}

fn backdrop(x: f32, y: f32) -> Color {
    let glow = |cx: f32, cy: f32, r: f32| {
        (1. - ((x - cx).powi(2) + (y - cy).powi(2)) / (r * r))
            .max(0.)
            .powi(2)
    };
    let mut c = [222., 234., 255.];
    for (cx, cy, r, color) in [
        (55., 95., 195., [173., 225., 255.]),
        (375., 113., 264., [161., 162., 255.]),
        (479., 351., 213., [129., 234., 255.]),
        (19., 478., 265., [176., 164., 255.]),
        (338., 600., 222., [224., 183., 254.]),
    ] {
        c = blend(c, color, glow(cx, cy, r));
    }
    if y < 96. && x > 250. {
        c = planet(c, x, y);
    }
    let d = rounded(x - 20., y - 94., 424., 470., 26.);
    c = blend(
        c,
        [67., 84., 170.],
        (1. - d.abs() / 19.).max(0.).powi(2) * 0.22,
    );
    let frost = blend(c, WHITE, 0.68 + (1. - y / HEIGHT as f32) * 0.08);
    c = blend(c, frost, 0.5 - d);
    c = blend(c, WHITE, 1.1 - d.abs());
    // Information marker and separator above the readiness notice.
    if (44. ..420.).contains(&x) {
        c = blend(c, [117., 140., 196.], (1. - (y - 405.).abs()) * 0.4);
    }
    let a = (x - 55.).abs();
    let b = y - 425.;
    let radius = (a * a + b * b).sqrt();
    let mark = (1.2 - (radius - 8.).abs())
        .max(1.35 - a.max((b - 1.7).abs() - 1.5))
        .max(1.4 - a.max((b + 3.).abs()));
    blend(c, [64., 83., 178.], mark)
}

struct Brush(HBRUSH);
impl Drop for Brush {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
thread_local! {
    static GLASS: RefCell<Option<Brush>> = const { RefCell::new(None) };
}

pub(super) unsafe fn prepare() {
    // GDI copies the packed DIB. Keep one pattern brush per UI thread and
    // regenerate only on a scale change, never per keystroke or timer tick.
    let (width, height) = (px(WIDTH), px(HEIGHT));
    let scale = SCALE.get() as f32 / 96.;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as _,
        biWidth: width,
        biHeight: height,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let n = size_of::<BITMAPINFOHEADER>() / size_of::<u32>();
    let mut dib = vec![0u32; n + (width * height) as usize];
    dib.as_mut_ptr().cast::<BITMAPINFOHEADER>().write(header);
    for (i, row) in dib[n..].chunks_exact_mut(width as usize).rev().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            *value = pixel(backdrop((j as f32 + 0.5) / scale, (i as f32 + 0.5) / scale));
        }
    }
    let brush = CreateDIBPatternBrushPt(dib.as_ptr().cast(), DIB_RGB_COLORS);
    GLASS.replace((!brush.0.is_null()).then_some(Brush(brush)));
}

unsafe fn pattern() -> HBRUSH {
    GLASS.with_borrow(|b| {
        b.as_ref()
            .map_or_else(|| HBRUSH(GetStockObject(WHITE_BRUSH).0), |b| b.0)
    })
}

pub(super) unsafe fn label(w: HWND, child: HWND, dc: HDC) -> LRESULT {
    let mut p = [POINT::default()];
    MapWindowPoints(Some(w), Some(child), &mut p);
    let _ = SetBrushOrgEx(dc, p[0].x, p[0].y, None);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(
        dc,
        match GetDlgCtrlID(child) {
            BRAND => BLUE,
            STATUS | HINT | 13 => rgb(0x405374),
            _ => NAVY,
        },
    );
    LRESULT(pattern().0 as _)
}

pub(super) unsafe fn background(w: HWND, dc: HDC) {
    let mut r = RECT::default();
    let _ = GetClientRect(w, &mut r);
    FillRect(dc, &r, pattern());
    let key = control(w, KEY);
    if !key.0.is_null() && IsWindowVisible(key).as_bool() {
        let old = SetViewportOrgEx(dc, px(44), px(318), None);
        if old.as_bool() {
            panel(
                dc,
                px(272),
                px(38),
                44.,
                318.,
                Style::Field,
                GetFocus() == key,
            );
            let _ = SetViewportOrgEx(dc, 0, 0, None);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Field,
    Primary,
    Secondary,
    Disabled,
}

unsafe fn panel(
    dc: HDC,
    width: i32,
    height: i32,
    left: f32,
    top: f32,
    style: Style,
    pressed: bool,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let s = SCALE.get() as f32 / 96.;
    let w = width as f32 / s;
    let h = height as f32 / s;
    let mut pixels = vec![0u32; (width * height) as usize];
    for (i, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let y = (i as f32 + 0.5) / s;
        for (j, p) in row.iter_mut().enumerate() {
            let x = (j as f32 + 0.5) / s;
            let d = rounded(x, y, w, h, if h > 40. { 14. } else { 11. });
            let mut color = match style {
                Style::Field => [249., 251., 255.],
                Style::Primary => blend([47., 97., 229.], [101., 66., 221.], x / w),
                Style::Secondary => [236., 240., 255.],
                Style::Disabled => [221., 229., 244.],
            };
            let border = if style == Style::Field && pressed {
                [95., 110., 219.]
            } else if style == Style::Primary {
                [96., 116., 244.]
            } else {
                [186., 202., 231.]
            };
            if pressed && style != Style::Field {
                color = blend(color, [21., 36., 69.], 0.14);
            }
            color = blend(color, border, 1.5 + d);
            if d > -0.5 {
                color = blend(color, backdrop(left + x, top + y), 0.5 + d);
            }
            *p = pixel(color);
        }
    }
    draw(dc, width, height, &pixels);
}

unsafe fn draw(dc: HDC, width: i32, height: i32, pixels: &[u32]) {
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
    SetDIBitsToDevice(
        dc,
        0,
        0,
        width as _,
        height as _,
        0,
        0,
        0,
        height as _,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
    );
}

unsafe fn origin(h: HWND) -> (f32, f32) {
    let mut p = [POINT::default()];
    MapWindowPoints(Some(h), GetParent(h).ok(), &mut p);
    let s = SCALE.get() as f32 / 96.;
    (p[0].x as f32 / s, p[0].y as f32 / s)
}

unsafe fn title(h: HWND, dc: HDC, mut rect: RECT, color: COLORREF, center: bool) {
    let mut buf = [0u16; 128];
    let len = GetWindowTextW(h, &mut buf) as usize;
    let f = SendMessageW(h, WM_GETFONT, None, None);
    let old = SelectObject(dc, HGDIOBJ(f.0 as _));
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color);
    let flags = if center {
        DT_CENTER
    } else if matches!(GetDlgCtrlID(h), SERVICE | PROCESSING | EFFORT) {
        rect.left += px(13);
        rect.right -= px(36);
        DT_LEFT
    } else {
        rect.left += px(24);
        DT_LEFT
    };
    DrawTextW(
        dc,
        &mut buf[..len],
        &mut rect,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
}

pub(super) unsafe fn button(d: &DRAWITEMSTRUCT) {
    let (h, dc, r) = (d.hwndItem, d.hDC, d.rcItem);
    let (x, y) = origin(h);
    let (style, color) = if !IsWindowEnabled(h).as_bool() {
        (Style::Disabled, rgb(0x556582))
    } else if matches!(d.CtlID as i32, RUN | ALLOW) {
        (Style::Primary, PAPER)
    } else {
        (Style::Secondary, BLUE)
    };
    panel(
        dc,
        r.right,
        r.bottom,
        x,
        y,
        style,
        d.itemState.0 & ODS_SELECTED.0 != 0,
    );
    title(h, dc, r, color, true);
    if d.itemState.0 & ODS_FOCUS.0 != 0 {
        let mut rect = r;
        let _ = InflateRect(&mut rect, -px(5), -px(5));
        let _ = DrawFocusRect(dc, &rect);
    }
}

pub(super) unsafe fn style_selectors(w: HWND) -> Fallible<()> {
    for id in [
        SERVICE,
        MODEL,
        ENV_SOURCE,
        VAULT_SOURCE,
        TEXT_ONLY,
        STREAM,
        PROCESSING,
        EFFORT,
    ] {
        if !SetWindowSubclass(control(w, id), Some(selector), 1, 0).as_bool() {
            return Err("Could not initialize the model selector.");
        }
    }
    Ok(())
}

pub(super) unsafe fn align_fields(w: HWND) {
    // A resize resets the native selection height. Match the neighbouring
    // button after MoveWindow, including the OS-specific combo border.
    send(w, MODEL, CB_SETDROPPEDWIDTH, px(376) as usize, 0);
    for id in [SERVICE, MODEL] {
        let mut bounds = RECT::default();
        if GetWindowRect(control(w, id), &mut bounds).is_ok() {
            let delta = px(38) - (bounds.bottom - bounds.top);
            if delta != 0 {
                let height = send(w, id, CB_GETITEMHEIGHT, usize::MAX, 0);
                send(w, id, CB_SETITEMHEIGHT, usize::MAX, height + delta as isize);
            }
        }
    }
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as _,
        ..Default::default()
    };
    let model = control(w, MODEL);
    if GetComboBoxInfo(model, &mut info).is_ok() {
        let mut rect = RECT::default();
        let _ = GetClientRect(model, &mut rect);
        let _ = MoveWindow(
            info.hwndItem,
            px(12),
            (rect.bottom - px(22)) / 2,
            rect.right - px(48),
            px(22),
            true,
        );
        let _ = SetWindowSubclass(info.hwndItem, Some(hint), MODEL as usize, 0);
    }
}

unsafe fn option(h: HWND, dc: HDC, r: RECT, radio: bool, focus: bool) {
    let on = SendMessageW(h, BM_GETCHECK, None, None).0 == 1;
    let enabled = IsWindowEnabled(h).as_bool();
    let (left, top) = origin(h);
    let size = px(18);
    let s = SCALE.get() as f32 / 96.;
    let mut pixels = vec![0; (size * r.bottom) as usize];
    let accent = if enabled {
        [69., 87., 213.]
    } else {
        [116., 129., 157.]
    };
    for (i, p) in pixels.iter_mut().enumerate() {
        let x = ((i as i32 % size) as f32 + 0.5) / s;
        let y = ((i as i32 / size) as f32 + 0.5) / s;
        let dy = y - r.bottom as f32 / (2. * s);
        let d = rounded(x - 1., dy + 8., 16., 16., if radio { 8. } else { 4. });
        let mut c = if on {
            accent
        } else {
            blend(WHITE, [134., 154., 189.], 1.8 + d)
        };
        if on {
            let tick = if radio {
                (x - 9.).hypot(dy) - 4.
            } else {
                let dy = dy + 0.8;
                ((dy - 3.5 + (x - 7.5).abs()).abs() - 1.25).max((x - 9.).abs() - 4.5)
            };
            c = blend(c, WHITE, 0.5 - tick);
        }
        *p = pixel(blend(c, backdrop(left + x, top + y), 0.5 + d));
    }
    if let Ok(parent) = GetParent(h) {
        label(parent, h, dc);
        FillRect(dc, &r, pattern());
    }
    draw(dc, size, r.bottom, &pixels);
    title(h, dc, r, if enabled { NAVY } else { rgb(0x556582) }, false);
    if focus {
        let _ = DrawFocusRect(dc, &r);
    }
}

// Only replace the closed selector's paint. The dropdown list, filter,
// editable child, keyboard navigation and accessibility remain native.
unsafe extern "system" fn selector(
    h: HWND,
    m: u32,
    k: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if matches!(m, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC) {
        let dc = HDC(k.0 as _);
        SetBkColor(dc, FIELD);
        SetDCBrushColor(dc, FIELD);
        SetTextColor(dc, NAVY);
        return LRESULT(GetStockObject(DC_BRUSH).0 as _);
    }
    if !matches!(m, WM_PAINT | WM_PRINTCLIENT) {
        let result = DefSubclassProc(h, m, k, l);
        if matches!(
            m,
            WM_SETFOCUS
                | WM_KILLFOCUS
                | CB_SETCURSEL
                | WM_ENABLE
                | WM_LBUTTONUP
                | WM_KEYUP
                | BM_SETCHECK
                | BM_SETSTATE
        ) {
            let _ = InvalidateRect(Some(h), None, false);
        }
        return result;
    }
    let mut ps = PAINTSTRUCT::default();
    let dc = if m == WM_PAINT {
        BeginPaint(h, &mut ps)
    } else {
        HDC(k.0 as _)
    };
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let (x, y) = origin(h);
    let focus = GetFocus() == h || IsChild(h, GetFocus()).as_bool();
    let id = GetDlgCtrlID(h);
    if matches!(id, ENV_SOURCE | VAULT_SOURCE | TEXT_ONLY | STREAM) {
        option(h, dc, r, matches!(id, ENV_SOURCE | VAULT_SOURCE), focus);
        if m == WM_PAINT {
            let _ = EndPaint(h, &ps);
        }
        return LRESULT(0);
    }
    panel(dc, r.right, r.bottom, x, y, Style::Field, focus);
    if matches!(GetDlgCtrlID(h), SERVICE | PROCESSING | EFFORT) {
        title(
            h,
            dc,
            r,
            if IsWindowEnabled(h).as_bool() {
                NAVY
            } else {
                rgb(0x556582)
            },
            false,
        );
    }
    let pen = CreatePen(PS_SOLID, px(2), rgb(0x657696));
    let old = SelectObject(dc, pen.into());
    let mid = r.bottom / 2;
    let _ = MoveToEx(dc, r.right - px(24), mid - px(2), None);
    let _ = LineTo(dc, r.right - px(19), mid + px(3));
    let _ = LineTo(dc, r.right - px(14), mid - px(2));
    SelectObject(dc, old);
    let _ = DeleteObject(pen.into());
    if m == WM_PAINT {
        let _ = EndPaint(h, &ps);
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Interactive Windows test of the native Setup surface with synthetic fields"]
    fn native_setup_fields() {
        crate::desktop::interactive::isolated(|| unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None).unwrap().into();
            register_test_class(instance);
            let mut setup = Surface::new(instance, false).unwrap();
            let w = setup.w;
            for id in [12, 13, DENY, ALLOW, STOP] {
                show(w, id, false);
            }
            send(w, SERVICE, CB_SETCURSEL, 0, 0);
            send(w, VAULT_SOURCE, BM_SETCHECK, 1, 0);
            text(w, HINT, Service::OpenAI.endpoint(false));
            text(w, MODEL, "gpt-6-luna");
            text(
                w,
                STATUS,
                "Enter an API key. Fetch or Launch saves it in Windows Credential Manager.",
            );
            setup.place(w, WIDTH, HEIGHT, false);
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            assert_eq!(get(w, MODEL), "gpt-6-luna");
            assert!(get(w, KEY).is_empty());
            assert_ne!(GetWindowLongW(control(w, KEY), GWL_STYLE) & ES_PASSWORD, 0);
            let mut area = RECT::default();
            GetClientRect(w, &mut area).unwrap();
            for id in [RUN, FETCH, SERVICE, MODEL, KEY, STREAM, STATUS] {
                let field = control(w, id);
                let mut r = RECT::default();
                GetWindowRect(field, &mut r).unwrap();
                let mut point = POINT {
                    x: r.right,
                    y: r.bottom,
                };
                assert!(ScreenToClient(w, &mut point).as_bool());
                assert!(point.x <= area.right && point.y <= area.bottom, "{id}");
            }
            let mut model = RECT::default();
            let mut fetch = RECT::default();
            GetWindowRect(control(w, MODEL), &mut model).unwrap();
            GetWindowRect(control(w, FETCH), &mut fetch).unwrap();
            assert_eq!((model.top, model.bottom), (fetch.top, fetch.bottom));
            assert!(!Config::read(w).choice.fast);
            text(w, MODEL, "gpt-6.1-terra");
            send(w, PROCESSING, CB_SETCURSEL, 1, 0);
            assert!(Config::read(w).choice.fast);
            assert!(!Config::read(w).choice.low);
            send(w, EFFORT, CB_SETCURSEL, 1, 0);
            assert!(Config::read(w).choice.low);
            send(w, SERVICE, CB_SETCURSEL, 1, 0);
            assert!(!Config::read(w).choice.fast);
            let mut speed = RECT::default();
            let mut status = RECT::default();
            GetWindowRect(control(w, PROCESSING), &mut speed).unwrap();
            GetWindowRect(control(w, STATUS), &mut status).unwrap();
            assert!(speed.bottom <= status.top);
        })
    }

    #[test]
    fn setup_fits_work_area_with_caption_and_taskbar() {
        for (dpi, width, height) in [
            (96, 1920, 1032),
            (120, 1366, 708),
            (144, 1920, 1008),
            (144, 1280, 720),
            (192, 3840, 2064),
        ] {
            let scale = fit(
                dpi,
                RECT {
                    left: -width,
                    right: 0,
                    top: 40,
                    bottom: 40 + height,
                },
            );
            assert!(scale <= dpi);
            assert!(HEIGHT * scale / 96 + 54 * dpi / 96 <= height);
            assert!(WIDTH * scale / 96 + 24 <= width);
            if height >= 1000 {
                assert_eq!(scale, dpi);
            }
        }
    }
}
