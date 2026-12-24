//! Short, time-based transitions on the UI pump. No sleeps or nested pumps.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Transition {
    Show,
    Minimize,
    Exit,
}

pub(super) struct Motion {
    pub kind: Transition,
    window: HWND,
    started: Instant,
    origin: POINT,
    distance: i32,
}

fn amount(kind: Transition, elapsed: Duration) -> f32 {
    let opening = kind == Transition::Show;
    let duration = if opening { 0.19 } else { 0.145 };
    let t = (elapsed.as_secs_f32() / duration).min(1.0);
    if opening {
        1.0 - (1.0 - t).powi(3)
    } else {
        1.0 - t * t
    }
}

impl Motion {
    pub(super) unsafe fn begin(window: HWND, kind: Transition) -> Option<Self> {
        let mut enabled = 0i32;
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        if enabled == 0 || IsIconic(window).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(window, &mut rect).ok()?;
        let m = Self {
            kind,
            window,
            started: Instant::now(),
            origin: POINT {
                x: rect.left,
                y: rect.top,
            },
            distance: if window == BAR_HWND.get() { px(12) } else { 0 },
        };
        m.frame().then_some(m)
    }

    pub(super) unsafe fn frame(&self) -> bool {
        let visibility = amount(self.kind, self.started.elapsed());
        let alpha = (visibility * 255.0).round() as u8;
        if SetLayeredWindowAttributes(self.window, COLORREF(0), alpha, LWA_ALPHA).is_err() {
            return false;
        }
        if self.distance > 0 && !IsIconic(self.window).as_bool() {
            let offset = ((1.0 - visibility) * self.distance as f32).round() as i32;
            let _ = SetWindowPos(
                self.window,
                None,
                self.origin.x,
                self.origin.y - offset,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if self.kind == Transition::Show {
            visibility < 1.0
        } else {
            visibility > 0.0
        }
    }

    pub(super) unsafe fn reset(&self) {
        self.restore_position();
        let _ = SetLayeredWindowAttributes(self.window, COLORREF(0), 255, LWA_ALPHA);
    }

    pub(super) unsafe fn restore_position(&self) {
        if self.distance > 0 && !IsIconic(self.window).as_bool() {
            let _ = SetWindowPos(
                self.window,
                None,
                self.origin.x,
                self.origin.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transitions_reach_their_endpoints_without_overshoot() {
        for kind in [Transition::Show, Transition::Minimize, Transition::Exit] {
            let frames = (0..=24)
                .map(|i| amount(kind, Duration::from_millis(i * 10)))
                .collect::<Vec<_>>();
            let opening = kind == Transition::Show;
            assert_eq!(frames[0], if opening { 0.0 } else { 1.0 });
            assert_eq!(frames[24], if opening { 1.0 } else { 0.0 });
            assert!(frames
                .windows(2)
                .all(|v| if opening { v[1] >= v[0] } else { v[1] <= v[0] }));
        }
    }
}
