//! Layout and interaction for the same native window in both sizes.
use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

static PACE: AtomicU8 = AtomicU8::new(1);
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::desktop) enum ActionSpeed {
    Deliberate,
    Balanced,
    Fast,
}
impl ActionSpeed {
    pub(in crate::desktop) fn delay_ms(self) -> u64 {
        match self {
            Self::Deliberate => 300,
            Self::Balanced => 120,
            Self::Fast => 0,
        }
    }
}
pub(in crate::desktop) fn action_speed() -> ActionSpeed {
    match PACE.load(Ordering::Relaxed) {
        0 => ActionSpeed::Deliberate,
        2 => ActionSpeed::Fast,
        _ => ActionSpeed::Balanced,
    }
}

pub(super) fn cycle_speed() -> &'static str {
    let next = (PACE.load(Ordering::Relaxed) + 1) % 3;
    PACE.store(next, Ordering::Relaxed);
    ["Deliberate", "Balanced", "Fast"][next as usize]
}

pub(super) fn colors() -> (COLORREF, COLORREF, COLORREF, COLORREF) {
    // COLORREF is BGR. Keep the native editable fields high contrast.
    let (bg, ink, paper, accent) = match THEME.get() {
        1 => (0x30251b, 0xffffff, 0x45382c, 0xf3e28a),
        2 => (0xdcefff, 0x111111, 0xf6fbff, 0x214878),
        _ => (0xf8f5ef, 0x392818, 0xffffff, 0x655900),
    };
    (
        COLORREF(bg),
        COLORREF(ink),
        COLORREF(paper),
        COLORREF(accent),
    )
}

fn compact_rect(id: i32, voice: bool) -> Option<[i32; 4]> {
    Some(match id {
        BAR => [12, 10, 242, 26],
        ANCHOR => [261, 6, 98, 30],
        COMPACT => [365, 6, 103, 30],
        CHANNELS => [12, 41, 456, 42],
        TARGET => [12, 83, 456, 42],
        STATUS => [12, 127, 456, 61],
        EDIT if !voice => [12, 195, 456, 44],
        ARM if voice => [12, 198, 151, 32],
        HOLD if voice => [168, 198, 149, 32],
        MIC if voice => [322, 198, 146, 32],
        MODE => [12, 249, 140, 180],
        VOICE => [158, 246, 85, 32],
        RUN => [249, 246, 71, 32],
        CORRECT => [326, 246, 142, 32],
        STOP => [12, 285, 117, 36],
        MUTE => [135, 285, 82, 36],
        PAUSE => [223, 285, 99, 36],
        END => [328, 285, 140, 36],
        _ => return None,
    })
}
fn settings_control(id: i32) -> bool {
    matches!(
        id,
        6 | 8
            | 11
            | 12
            | 13
            | KEY
            | STORE
            | DELETE
            | SAVE
            | CONNECT
            | TEST_TEXT
            | TEST_STREAM
            | TEST_IMAGE
            | SPEED
            | POINTER
            | PALETTE
            | FONT_SIZE
            | MARK_STYLE
            | ANCHOR
            | HOT
            | STOP_KEY
    )
}
fn position(area: RECT, sz: (i32, i32), old: (i32, i32), anchor: usize) -> (i32, i32) {
    let (left, top) = (area.left, area.top);
    let right = (area.right - sz.0).max(left);
    let bottom = (area.bottom - sz.1).max(top);
    let x = left + (right - left) / 2;
    let y = top + (bottom - top) / 2;
    match anchor {
        1 => (x, top),
        2 => (right, y),
        3 => (right, bottom),
        4 => (left, bottom),
        5 => (left, top),
        _ => (old.0.clamp(left, right), old.1.clamp(top, bottom)),
    }
}
fn avoid(area: RECT, size: (i32, i32), old: (i32, i32), tip: (i32, i32)) -> Option<(i32, i32)> {
    let covers = |(x, y): (i32, i32)| {
        tip.0 >= x - 32 && tip.0 < x + size.0 + 32 && tip.1 >= y - 32 && tip.1 < y + size.1 + 32
    };
    if !covers(old) {
        return None;
    }
    (1..=5)
        .map(|a| position(area, size, old, a))
        .find(|pos| !covers(*pos))
}
impl Ui {
    pub(super) fn avoid_mark(&self) {
        let Some(tip) = self.active.as_ref().and_then(|p| p.guidance.tip()) else {
            return;
        };
        unsafe {
            let mut r = RECT::default();
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetWindowRect(self.w, &mut r).is_err()
                || IsIconic(self.w).as_bool()
                || !GetMonitorInfoW(
                    MonitorFromWindow(self.w, MONITOR_DEFAULTTONEAREST),
                    &mut info,
                )
                .as_bool()
            {
                return;
            }
            if let Some((x, y)) = avoid(
                info.rcWork,
                (r.right - r.left, r.bottom - r.top),
                (r.left, r.top),
                tip,
            ) {
                let _ = SetWindowPos(
                    self.w,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
        }
    }
    pub(super) fn font_delta(&self) -> i32 {
        match self.msg(FONT_SIZE, CB_GETCURSEL, 0, 0) {
            1 => 2,
            2 => -1,
            _ => 0,
        }
    }
    pub(super) fn panel(&mut self, compact: bool) {
        let compact = compact && !self.active.as_ref().is_some_and(|p| p.reply.is_some());
        self.compact = compact;
        self.text(COMPACT, if compact { "&Details" } else { "&Panel" });
        self.text(
            PREFS,
            if self.settings {
                "&Session"
            } else {
                "&Settings"
            },
        );
        self.text(
            VOICE,
            if compact {
                if self.voice_panel {
                    "Text"
                } else {
                    "Voice"
                }
            } else if self.voice_panel {
                "Text panel"
            } else {
                "Voice panel"
            },
        );
        self.text(ANCHOR, if compact { "Move" } else { "Move panel" });
        unsafe {
            let mut old = RECT::default();
            let _ = GetWindowRect(self.w, &mut old);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let valid = GetMonitorInfoW(
                MonitorFromWindow(self.w, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .as_bool();
            let dpi = GetDpiForWindow(self.w).clamp(48, 768);
            let style = WINDOW_STYLE(GetWindowLongW(self.w, GWL_STYLE) as _);
            let mut frame = RECT::default();
            let _ = AdjustWindowRectExForDpi(&mut frame, style, false, WINDOW_EX_STYLE(0), dpi);
            let border = (frame.right - frame.left, frame.bottom - frame.top);
            let (width, height) = if compact { (480, 332) } else { (910, 658) };
            let work = info.rcWork;
            let mut scale = dpi as i32;
            if valid {
                scale = scale
                    .min((work.right - work.left - border.0) * 96 / width)
                    .min((work.bottom - work.top - border.1) * 96 / height)
                    .max(48);
            }
            let changed = SCALE.replace(scale) != scale;
            let size = (px(width) + border.0, px(height) + border.1);
            let (x, y) = if valid {
                position(
                    work,
                    size,
                    (old.left, old.top),
                    if compact { self.anchor } else { 0 },
                )
            } else {
                (old.left, old.top)
            };
            for &(id, normal) in &self.layout {
                let small = compact_rect(id, self.voice_panel);
                let shown = if compact {
                    small.is_some()
                } else if matches!(id, MASK_INPUT | APPLY_MASK) {
                    PREVIEW.with_borrow(Option::is_some)
                } else if id == CONTEXT {
                    PREVIEW.with_borrow(Option::is_none)
                } else if normal[0] >= 494 && normal[1] >= 250 {
                    settings_control(id) == self.settings
                } else {
                    true
                };
                let h = self.control(id);
                if !shown {
                    let _ = ShowWindow(h, SW_HIDE);
                    continue;
                }
                let [x, y, w, hgt] = if compact {
                    small.unwrap_or(normal)
                } else {
                    normal
                }
                .map(px);
                let _ = MoveWindow(h, x, y, w, hgt, false);
                let _ = ShowWindow(h, SW_SHOWNA);
            }
            let _ = SetWindowPos(
                self.w,
                Some(if compact || self.active.is_some() {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                }),
                x,
                y,
                size.0,
                size.1,
                SWP_NOACTIVATE,
            );
            if changed {
                let _ = PostMessageW(Some(self.w), EVENT, WPARAM(FONT_SIZE as _), LPARAM(0));
            }
            let focus = GetFocus();
            if !focus.is_invalid()
                && GetAncestor(focus, GA_ROOT) == self.w
                && !IsWindowVisible(focus).as_bool()
            {
                let _ = SetFocus(Some(self.control(STOP)));
            }
            let _ = RedrawWindow(
                Some(self.w),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
        self.indicators();
    }

    pub(super) fn indicators(&mut self) {
        let age = self.live.map(|at| at.elapsed().as_secs());
        self.last_tick = age;
        let title = match age {
            Some(t) => format!("Live {:02}:{:02}", t / 60, t % 60),
            None => "Orbit".into(),
        };
        let p = self.active.as_ref();
        let state = self.view.state;
        self.text(BAR, &format!("{title}   ·   {state:?}"));
        let mic = if self.blocked || self.view.unconfirmed {
            "Mic ?"
        } else if p.is_some_and(|p| p.talk) {
            match state {
                State::Listening => "Listening",
                State::Approval | State::Transcribing => "Mic off",
                _ => "Mic job",
            }
        } else if self.muted {
            "Muted"
        } else {
            "Mic off"
        };
        let screen = if self.share_pending {
            "Live request • Revoke to stop"
        } else if self.blocked || self.view.unconfirmed {
            "Capture ?"
        } else if p.is_some_and(|p| p.observing) {
            "Screen grant • review each frame"
        } else {
            "No screen grant"
        };
        let audio = if self.msg(CLOUD, BM_GETCHECK, 0, 0) == 1 {
            "OpenAI clip"
        } else {
            "Local ASR"
        };
        let mode = p.map_or_else(
            || MODES[self.msg(MODE, CB_GETCURSEL, 0, 0).clamp(0, 4) as usize],
            |p| p.task.mode,
        );
        self.text(
            CHANNELS,
            &format!(
                "{mic} · {screen}\r\n{} · {audio} · {} queued",
                mode_name(mode),
                self.queue.len()
            ),
        );
        self.enabled(LIVE, self.live.is_none() && p.is_none() && !self.blocked);
        self.enabled(END, self.live.is_some() && !self.ending);
        self.text(MUTE, if self.muted { "Unmute" } else { "Mute" });
        self.enabled(
            MIC,
            !self.muted
                && !self.blocked
                && p.is_none_or(|p| p.talk && p.finish.is_some() && p.reply.is_none()),
        );
        self.enabled(
            HOLD,
            !self.muted && !self.blocked && p.is_none_or(|p| p.talk),
        );
        self.enabled(ARM, !self.muted && !self.blocked && p.is_none());
        let resume = p.is_none() && !self.blocked && self.queue.iter().any(|q| q.partial.is_some());
        self.text(PAUSE, if resume { "Resume" } else { "Pause" });
        self.text(
            CORRECT,
            if self.compact && self.voice_panel {
                "Pause to speak"
            } else {
                "Correct"
            },
        );
        self.enabled(
            PAUSE,
            resume
                || p.is_some_and(|p| {
                    !p.talk && !p.play && MODES.contains(&p.task.mode) && p.requested.is_none()
                }),
        );
        self.enabled(
            CORRECT,
            p.is_some_and(|p| {
                !p.talk && !p.play && MODES.contains(&p.task.mode) && p.requested.is_none()
            }),
        );
        self.enabled(
            RUN,
            p.is_none() && !self.blocked && !(self.compact && self.voice_panel),
        );
        self.enabled(MODE, p.is_none() && !self.blocked);
        self.enabled(NEW, p.is_none() && !self.blocked);
        self.enabled(RECALL, p.is_none() && self.last.is_some() && !self.blocked);
        self.enabled(REVOKE, p.is_some());
        for id in [SLOT, CLEAR_MARKS, HIDE_MARK, DELETE_MARK] {
            self.enabled(id, p.is_some_and(|p| p.guidance.active()));
        }
    }
    pub(super) fn styling(&mut self, id: i32) {
        match id {
            PALETTE => {
                THEME.set(self.msg(id, CB_GETCURSEL, 0, 0) as usize);
                self.panel(self.compact)
            }
            SPEED => {
                PACE.store(self.msg(id, CB_GETCURSEL, 0, 0) as u8, Ordering::Relaxed);
                let label = match action_speed() {
                    ActionSpeed::Deliberate => "Deliberate",
                    ActionSpeed::Balanced => "Balanced",
                    ActionSpeed::Fast => "Fast",
                };
                self.text(
                    USAGE,
                    &format!(
                        "{label} • pre-action delay {} ms",
                        action_speed().delay_ms()
                    ),
                );
            }
            _ => {
                let (color, width, opacity) = match self.msg(MARK_STYLE, CB_GETCURSEL, 0, 0) {
                    1 => (0xbadd16, 6, 255),
                    2 => (0x954cff, 3, 180),
                    _ => (0x00baff, 4, 230),
                };
                self.appearance = Appearance {
                    color,
                    width,
                    opacity,
                    pointer: self.msg(POINTER, BM_GETCHECK, 0, 0) == 1,
                };
                if let Some(p) = &self.active {
                    p.guidance.style(self.appearance)
                }
            }
        }
    }
}
pub(super) fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Local => "Local",
        Mode::Answer => "Ask",
        Mode::Inspect => "Inspect",
        Mode::Guide => "Guide",
        Mode::Navigate => "Act",
        _ => "Test",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_always_keeps_stop_and_session_controls_in_bounds() {
        for voice in [false, true] {
            for id in [
                STOP, MUTE, PAUSE, END, STATUS, TARGET, COMPACT, VOICE, CHANNELS,
            ] {
                let [x, y, w, h] = compact_rect(id, voice).unwrap();
                assert!(x >= 0 && y >= 0 && x + w <= 480 && y + h <= 332);
            }
            assert_eq!(compact_rect(MIC, voice).is_some(), voice);
            assert_eq!(compact_rect(EDIT, voice).is_some(), !voice);
        }
    }
    #[test]
    fn placement_stays_inside_negative_work_area() {
        let r = RECT {
            left: -1920,
            top: -120,
            right: 0,
            bottom: 920,
        };
        for anchor in 0..6 {
            let (x, y) = position(r, (720, 530), (50, 1000), anchor);
            assert!((-1920..=-720).contains(&x) && (-120..=390).contains(&y));
        }
    }
}

#[cfg(test)]
#[test]
fn keep_stop_visible_and_move_only_if_marker_is_obscured() {
    let area = RECT {
        left: -1000,
        top: 0,
        right: 0,
        bottom: 700,
    };
    assert_eq!(avoid(area, (400, 300), (-1000, 10), (-100, 100)), None);
    let (x, y) = avoid(area, (400, 300), (-1000, 10), (-830, 200)).unwrap();
    assert!(x >= -1000 && x + 400 <= 0 && y >= 0 && y + 300 <= 700);
    assert!(x > -830 || y > 200 || x + 400 <= -830 || y + 300 <= 200);
}
