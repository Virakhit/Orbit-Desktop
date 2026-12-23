//! The worker owns a short-lived, click-through layered window. No input port.
use super::{
    agent::{Op, Step},
    control::Window,
    Fallible,
};
use orbit_desktop::{runtime::StopToken, screen::ScreenFrame};
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};
const ERR: &str = "Unable to draw the overlay";
pub struct Layer(HWND);
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
impl Layer {
    pub fn draw(window: &Window, p: &Step) -> Fallible<Self> {
        let r = window.rect;
        unsafe {
            let layer = Self(
                CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_LAYERED
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TRANSPARENT,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    r.x,
                    r.y,
                    r.width as _,
                    r.height as _,
                    None,
                    None,
                    None,
                    None,
                )
                .map_err(|_| ERR)?,
            );
            let h = layer.0;
            SetLayeredWindowAttributes(h, COLORREF(0), 230, LWA_COLORKEY | LWA_ALPHA)
                .map_err(|_| ERR)?;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(h);
            let dc = GetDC(Some(h));
            if dc.0.is_null() {
                return Err(ERR);
            }
            let rect = RECT {
                left: 0,
                top: 0,
                right: r.width as _,
                bottom: r.height as _,
            };
            let fill = FillRect(dc, &rect, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            let pen = CreatePen(
                PS_SOLID,
                if p.operation == Op::Highlight { 12 } else { 4 },
                COLORREF(0x00baff),
            );
            let old = SelectObject(dc, pen.into());
            let brush = SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
            let (x, y, a, b) = (p.x, p.y, p.end_x, p.end_y);
            let done = match p.operation {
                Op::Circle => Ellipse(dc, x, y, a, b),
                Op::Rectangle | Op::Highlight => Rectangle(dc, x, y, a, b),
                Op::Label => {
                    SetBkColor(dc, COLORREF(0x342318));
                    SetTextColor(dc, COLORREF(0xffffff));
                    TextOutW(dc, x, y, &p.text.encode_utf16().collect::<Vec<_>>())
                }
                _ => {
                    let mut points = vec![POINT { x, y }, POINT { x: a, y: b }];
                    if p.operation == Op::Arrow {
                        let angle = ((y - b) as f64).atan2((x - a) as f64);
                        for d in [-0.55, 0.55] {
                            points.push(POINT {
                                x: a + ((angle + d).cos() * 17.) as i32,
                                y: b + ((angle + d).sin() * 17.) as i32,
                            });
                            points.push(POINT { x: a, y: b });
                        }
                    }
                    Polyline(dc, &points)
                }
            };
            SelectObject(dc, old);
            SelectObject(dc, brush);
            let _ = DeleteObject(pen.into());
            ReleaseDC(Some(h), dc);
            if fill == 0 || !done.as_bool() || !GdiFlush().as_bool() {
                return Err(ERR);
            }
            Ok(layer)
        }
    }
}
pub fn show(window: &Window, p: &Step, frame: &ScreenFrame, stop: &StopToken) -> Fallible<()> {
    window.current(stop)?;
    let _layer = Layer::draw(window, p)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        stop.check()?;
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(90));
        if &window.capture(stop)? != frame {
            return Err("Screen changed. Cleared annotation.");
        }
    }
    Ok(())
}
