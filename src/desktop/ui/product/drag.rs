//! Horizontal placement belongs to the bar's UI thread, never the target window.
use super::*;

#[derive(Clone, Copy)]
struct Placement {
    work: RECT,
    width: i32,
    // Keep the pill's preferred centre even when a wider card has to shift inwards.
    centre: f64,
}

impl Placement {
    fn clamp(self, x: i32) -> i32 {
        x.clamp(
            self.work.left,
            (self.work.right - self.width).max(self.work.left),
        )
    }

    fn left(self) -> i32 {
        let span = self.work.right - self.work.left;
        let centre = (self.centre * f64::from(span)).round() as i32;
        self.clamp(self.work.left + centre - (self.width - px(OVERHANG)) / 2)
    }

    fn moved(mut self, x: i32) -> Self {
        let span = (self.work.right - self.work.left).max(1);
        let centre = self.clamp(x) - self.work.left + (self.width - px(OVERHANG)) / 2;
        self.centre = f64::from(centre) / f64::from(span);
        self
    }
}

#[derive(Clone, Copy)]
struct Press {
    start: i32,
    offset: i32,
    editor: bool,
    dragging: bool,
}

thread_local! {
    static POSITION: Cell<Placement> = Cell::new(Placement {
        work: RECT::default(), width: 0, centre: 0.5,
    });
    static DOWN: Cell<Option<Press>> = const { Cell::new(None) };
}

pub(super) fn place(work: RECT, width: i32) -> i32 {
    POSITION.set(Placement {
        work,
        width,
        ..POSITION.get()
    });
    left()
}

pub(super) fn left() -> i32 {
    POSITION.get().left()
}

unsafe fn screen_point(h: HWND, l: LPARAM) -> Option<POINT> {
    let mut pt = POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    };
    ClientToScreen(h, &mut pt).as_bool().then_some(pt)
}

pub(super) unsafe fn begin(bar: HWND, source: HWND, l: LPARAM) -> bool {
    if PRESS.get().is_some() || MASK.get().is_some() || IsIconic(bar).as_bool() {
        return false;
    }
    let Some(pt) = screen_point(source, l) else {
        return false;
    };
    SetCapture(bar);
    if GetCapture() != bar {
        return false;
    }
    DOWN.set(Some(Press {
        start: pt.x,
        offset: pt.x - left(),
        editor: source != bar,
        dragging: false,
    }));
    true
}

unsafe fn cancel(bar: HWND) {
    if DOWN.take().is_some() && GetCapture() == bar {
        let _ = ReleaseCapture();
    }
}

unsafe fn update(bar: HWND, pt: POINT) {
    let Some(mut press) = DOWN.get() else { return };
    if !press.dragging {
        let threshold = GetSystemMetricsForDpi(SM_CXDRAG, GetDpiForWindow(bar)).max(1);
        if (pt.x - press.start).abs() < threshold {
            return;
        }
        press.dragging = true;
        DOWN.set(Some(press));
        cursor();
    }
    let old = left();
    let next = POSITION.get().moved(pt.x - press.offset);
    if next.left() == old {
        return;
    }
    let mut rect = RECT::default();
    if GetWindowRect(bar, &mut rect).is_ok()
        && SetWindowPos(
            bar,
            None,
            next.left(),
            rect.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .is_ok()
    {
        POSITION.set(next);
    }
}

// An inactive HWND can miss mouse messages outside its visible region.
// Sample only during a press. Never turn a missed release into a click.
pub(super) unsafe fn poll(bar: HWND) {
    if DOWN.get().is_none() {
        return;
    }
    let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
        VK_RBUTTON
    } else {
        VK_LBUTTON
    };
    let mut pt = POINT::default();
    if GetCapture() != bar
        || GetAsyncKeyState(button.0.into()) >= 0
        || GetCursorPos(&mut pt).is_err()
    {
        cancel(bar);
    } else {
        update(bar, pt);
    }
}

unsafe fn cursor() {
    if let Ok(arrow) = LoadCursorW(None, IDC_SIZEWE) {
        SetCursor(Some(arrow));
    }
}

pub(super) unsafe fn handle(bar: HWND, m: u32, k: WPARAM, l: LPARAM) -> bool {
    match m {
        WM_SETCURSOR if HWND(k.0 as _) == bar => {
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() && ScreenToClient(bar, &mut p).as_bool() && p.y < px(42)
            {
                cursor();
                return true;
            }
        }
        WM_LBUTTONDOWN if ((l.0 >> 16) as i16 as i32) < px(42) => return begin(bar, bar, l),
        WM_MOUSEMOVE | WM_LBUTTONUP if DOWN.get().is_some() => {
            let Some(pt) = screen_point(bar, l) else {
                cancel(bar);
                return true;
            };
            update(bar, pt);
            if m == WM_LBUTTONUP {
                let click = DOWN.get().is_some_and(|p| p.editor && !p.dragging);
                cancel(bar);
                let edit = control(bar, EDIT);
                if click && WindowFromPoint(pt) == edit && IsWindowEnabled(edit).as_bool() {
                    let _ = SetForegroundWindow(bar);
                    let _ = SetFocus(Some(edit));
                }
            }
            return true;
        }
        WM_CAPTURECHANGED => DOWN.set(None),
        WM_CANCELMODE | WM_DPICHANGED | WM_DISPLAYCHANGE | WM_DESTROY => cancel(bar),
        WM_SHOWWINDOW if k.0 == 0 => cancel(bar),
        WM_SIZE if k.0 as u32 == SIZE_MINIMIZED => cancel(bar),
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_keep_the_preferred_centre_and_fit_the_work_area() {
        for dpi in [96, 144] {
            SCALE.set(dpi);
            let work = RECT {
                left: -1920,
                right: 0,
                ..Default::default()
            };
            let pill = Placement {
                work,
                width: px(328),
                centre: 0.5,
            };
            assert_eq!(pill.left(), -960 - px(322) / 2);
            for destination in [-5000, -1200, 900] {
                let moved = pill.moved(destination);
                let card = Placement {
                    width: px(492),
                    ..moved
                };
                let collapsed = Placement {
                    width: pill.width,
                    ..card
                };
                assert_eq!(collapsed.left(), destination.clamp(-1920, -px(328)));
                assert!((-1920..=-px(492)).contains(&card.left()));
                if destination == -1200 {
                    assert_eq!(card.left(), destination - px(82));
                }
            }
        }
    }

    #[test]
    #[ignore = "Requires a Windows desktop for native capture on an isolated, hidden command bar"]
    fn native_bar_drag() {
        unsafe fn mouse(window: HWND, message: u32, x: i32, y: i32) {
            let xy = LPARAM(((y << 16) | (x & 0xffff)) as isize);
            SendMessageW(
                window,
                message,
                Some(WPARAM(usize::from(message != WM_LBUTTONUP))),
                Some(xy),
            );
        }
        unsafe fn rect(w: HWND) -> RECT {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).unwrap();
            r
        }
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None).unwrap().into();
            register_test_class(instance);
            let mut surface = Surface::new(instance, true).unwrap();
            let w = surface.w;
            let edit = control(w, EDIT);
            surface.place(w, 328, 42, false);
            let initial = rect(w);
            let delta = px(80);
            let x = rect(edit).left - initial.left + px(50);
            mouse(edit, WM_LBUTTONDOWN, px(50), px(8));
            assert_eq!(GetCapture(), w);
            mouse(w, WM_MOUSEMOVE, x + 1, 500);
            assert_eq!(rect(w), initial);
            mouse(w, WM_MOUSEMOVE, x + delta, 500);
            assert_eq!(rect(w).left, initial.left + delta);
            mouse(w, WM_LBUTTONUP, x, 500);
            assert_ne!(GetCapture(), w);
            let moved = rect(w);
            assert_eq!(moved.top, initial.top);
            assert_eq!(moved.left, initial.left + delta);
            assert_ne!(GetForegroundWindow(), w);
            surface.place(w, 450, 252, false);
            surface.place(w, 328, 42, false);
            assert_eq!(rect(w), moved);
            text(w, EDIT, "draft");
            mouse(w, WM_LBUTTONDOWN, px(10), px(22));
            mouse(w, WM_MOUSEMOVE, px(10) - delta * 2, -80);
            assert_eq!(rect(w).left, initial.left - delta);
            assert_eq!(rect(w).top, initial.top);
            SendMessageW(w, WM_CANCELMODE, None, None);
            assert_ne!(GetCapture(), w);
            mouse(w, WM_MOUSEMOVE, px(10) + delta, 50);
            assert_eq!(rect(w).left, initial.left - delta);
            assert_eq!(get(w, EDIT), "draft");
            println!(
                "dpi={} start={} right={} left={} top={}",
                SCALE.get(),
                initial.left,
                moved.left,
                rect(w).left,
                initial.top
            );
        }
    }
}
