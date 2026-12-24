//! Per-worker guidance. No pointer movement, input port or global listener.
use super::{
    agent::{Op, Step},
    control::Window,
    native::handle,
    Fallible,
};
use orbit_desktop::{
    overlay::{Annotation, Mark, MarkScope, OverlayId, ScopedMarks},
    runtime::StopToken,
    screen::{Point, Rect, ScreenFrame, WindowId},
};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

const ERR: &str = "Unable to draw the overlay";
const STALE: &str = "Screen changed. Cleared annotations. Observe again.";
const STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    WS_EX_TOPMOST.0
        | WS_EX_LAYERED.0
        | WS_EX_NOACTIVATE.0
        | WS_EX_TOOLWINDOW.0
        | WS_EX_TRANSPARENT.0,
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Appearance {
    pub color: u32,
    pub width: i32,
    pub opacity: u8,
    pub pointer: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            color: 0x00baff,
            width: 4,
            opacity: 230,
            pointer: true,
        }
    }
}

#[derive(Default)]
struct Controls {
    orbit: Option<WindowId>,
    style: Appearance,
    hidden: u8,
    deleted: u8,
    clear: bool,
    cleanup_failed: bool,
    active: bool,
    tip: Option<(i32, i32)>,
    slots: usize,
}
/// Shared only by the GUI and this job's worker. Never transfer an HWND
/// or an approval to a replacement worker.
#[derive(Clone, Default)]
pub(super) struct Guidance(Arc<Mutex<Controls>>);
thread_local! {
    static CURRENT:RefCell<Guidance>=RefCell::new(Guidance::default());
}
impl Guidance {
    pub fn new(orbit: WindowId, style: Appearance) -> Self {
        Self(Arc::new(Mutex::new(Controls {
            orbit: Some(orbit),
            style,
            ..Controls::default()
        })))
    }
    pub fn install(&self) {
        CURRENT.set(self.clone());
    }
    pub fn active(&self) -> bool {
        self.0.lock().is_ok_and(|c| c.active)
    }
    pub fn tip(&self) -> Option<(i32, i32)> {
        self.0.lock().ok().and_then(|c| c.tip)
    }
    pub fn slots(&self) -> usize {
        self.0.lock().map_or(3, |c| c.slots.max(3))
    }
    pub fn released(&self) -> bool {
        self.0.lock().is_ok_and(|c| !c.cleanup_failed && !c.active)
    }
    pub fn style(&self, style: Appearance) {
        if let Ok(mut c) = self.0.lock() {
            c.style = style
        }
    }
    pub fn edit(&self, slot: usize, remove: bool) {
        if let Ok(mut c) = self.0.lock() {
            if !c.active || slot >= c.slots {
                return;
            }
            if remove {
                c.deleted |= 1 << slot
            } else {
                c.hidden ^= 1 << slot
            }
        }
    }
    pub fn clear(&self) {
        if let Ok(mut c) = self.0.lock() {
            c.clear = true
        }
    }
}
fn marker_tip(rect: Rect, x: i32, y: i32) -> Option<(i32, i32)> {
    if x as u32 >= rect.width || y as u32 >= rect.height {
        return None;
    }
    Some((rect.x.checked_add(x)?, rect.y.checked_add(y)?))
}
fn shape(p: &Step) -> Fallible<Mark> {
    let from = Point { x: p.x, y: p.y };
    let to = Point {
        x: p.end_x,
        y: p.end_y,
    };
    let bounds = Rect {
        x: from.x,
        y: from.y,
        width: to.x.abs_diff(from.x),
        height: to.y.abs_diff(from.y),
    };
    if matches!(p.operation, Op::Circle | Op::Rectangle | Op::Highlight)
        && (to.x <= from.x || to.y <= from.y)
    {
        return Err(ERR);
    }
    Ok(Mark::Shape(match p.operation {
        Op::Label if super::agent::safe_text(&p.text) && p.text.chars().count() <= 48 => {
            Annotation::Text {
                at: from,
                text: p.text.clone(),
            }
        }
        Op::Arrow => Annotation::Arrow { from, to },
        Op::Stroke => Annotation::Stroke {
            points: vec![from, to],
        },
        Op::Rectangle => Annotation::Outline { bounds },
        Op::Highlight => Annotation::Highlight { bounds },
        Op::Circle => return Ok(Mark::Circle(bounds)),
        _ => return Err(ERR),
    }))
}
fn collection(scope: MarkScope, p: &Step) -> Fallible<ScopedMarks> {
    if p.job != scope.job || p.observation != scope.revision {
        return Err(STALE);
    }
    let mut marks = ScopedMarks::new(scope).map_err(|_| ERR)?;
    marks.put(scope, OverlayId(0), shape(p)?).map_err(|_| ERR)?;
    let (x, y) = if matches!(p.operation, Op::Arrow | Op::Stroke) {
        (p.end_x, p.end_y)
    } else {
        (p.x, p.y)
    };
    marker_tip(scope.bounds, x, y).ok_or(ERR)?;
    // A separate pointer and badge can be hidden or removed independently.
    let w = scope.bounds.width as i32;
    let h = scope.bounds.height as i32;
    let size = (scope.dpi as i32).clamp(48, 768) / 3;
    let tail = Point {
        x: if x >= size {
            x - size
        } else {
            x.saturating_add(size).min(w - 1)
        },
        y: if y >= size {
            y - size
        } else {
            y.saturating_add(size).min(h - 1)
        },
    };
    if tail != (Point { x, y }) {
        marks
            .put(
                scope,
                OverlayId(1),
                Mark::Shape(Annotation::Arrow {
                    from: tail,
                    to: Point { x, y },
                }),
            )
            .map_err(|_| ERR)?;
    }
    let at = Point {
        x: tail.x.min((w - size * 3).max(0)),
        y: (tail.y - size).clamp(0, (h - size).max(0)),
    };
    marks
        .put(
            scope,
            OverlayId(2),
            Mark::Shape(Annotation::Text {
                at,
                text: "Orbit".into(),
            }),
        )
        .map_err(|_| ERR)?;
    Ok(marks)
}

// Slot 0 is the primary cue. Slots 1 and 2 are its marker and label.
// Additional cues share the exact job, observation and target of slot 0.
fn batch(scope: MarkScope, steps: &[Step]) -> Fallible<ScopedMarks> {
    let (p, rest) = steps.split_first().ok_or(ERR)?;
    if rest.len() > 5 {
        return Err(ERR);
    }
    let mut marks = collection(scope, p)?;
    for (i, step) in rest.iter().enumerate() {
        if step.target != p.target || step.job != scope.job || step.observation != scope.revision {
            return Err(STALE);
        }
        marks
            .put(scope, OverlayId(i as u64 + 3), shape(step)?)
            .map_err(|_| ERR)?;
    }
    Ok(marks)
}

// Auxiliary pointer and badge share the main cue's anchor. Draw them
// underneath the requested annotations, including the opaque text box.
fn paint_order(marks: &ScopedMarks) -> impl Iterator<Item = (OverlayId, &Mark)> {
    marks
        .visible()
        .filter(|(id, _)| matches!(id.0, 1 | 2))
        .chain(marks.visible().filter(|(id, _)| !matches!(id.0, 1 | 2)))
}

pub struct Layer {
    hwnd: HWND,
    marks: ScopedMarks,
    scope: MarkScope,
    control: Guidance,
    painted: Option<(Appearance, u8, u8, RECT)>,
}
impl Drop for Layer {
    fn drop(&mut self) {
        let failed = unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            DestroyWindow(self.hwnd).is_err()
        };
        if let Ok(mut c) = self.control.0.lock() {
            c.active = false;
            c.tip = None;
            c.cleanup_failed |= failed;
        }
    }
}
impl Layer {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn draw(window: &Window, p: &Step) -> Fallible<Self> {
        Self::open(window, std::slice::from_ref(p), &StopToken::default())
    }
    fn open(window: &Window, steps: &[Step], stop: &StopToken) -> Fallible<Self> {
        let p = steps.first().ok_or(ERR)?;
        window.current(stop)?;
        let r = window.rect;
        if window.layout.display_containing_rect(r).map(|d| d.id) != Some(window.monitor) {
            return Err(STALE);
        }
        let scope = MarkScope {
            job: p.job,
            revision: p.observation,
            window: window.root,
            monitor: window.monitor,
            dpi: unsafe { GetDpiForWindow(handle(window.root)) },
            bounds: r,
        };
        let marks = batch(scope, steps)?;
        let control = CURRENT.with_borrow(Clone::clone);
        let hwnd = unsafe {
            CreateWindowExW(
                STYLE,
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
        }
        .map_err(|_| ERR)?;
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        let mut layer = Self {
            hwnd,
            marks,
            scope,
            control,
            painted: None,
        };
        window.current(stop)?;
        if !layer.refresh()? {
            return Err("Guidance cancelled");
        }
        stop.check()?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
        }
        layer.painted = None;
        layer.refresh()?;
        {
            let mut c = layer.control.0.lock().map_err(|_| ERR)?;
            c.slots = steps.len() + 2;
            c.tip = if matches!(p.operation, Op::Arrow | Op::Stroke) {
                marker_tip(r, p.end_x, p.end_y)
            } else {
                marker_tip(r, p.x, p.y)
            };
            c.active = true;
        }
        Ok(layer)
    }
    fn refresh(&mut self) -> Fallible<bool> {
        let (style, hidden, deleted, orbit) = {
            let c = self.control.0.lock().map_err(|_| ERR)?;
            if c.clear {
                self.marks.clear();
                return Ok(false);
            }
            (c.style, c.hidden, c.deleted, c.orbit)
        };
        let r = self.scope.bounds;
        let mut exclude = RECT::default();
        if let Some(id) = orbit {
            unsafe { GetWindowRect(handle(id), &mut exclude) }.map_err(|_| ERR)?;
        }
        let mut actual = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut actual) }.map_err(|_| ERR)?;
        if actual.left != r.x
            || actual.top != r.y
            || actual.right.abs_diff(actual.left) != r.width
            || actual.bottom.abs_diff(actual.top) != r.height
            || unsafe { GetDpiForWindow(handle(self.scope.window)) } != self.scope.dpi
        {
            return Err(STALE);
        }
        let key = (style, hidden, deleted, exclude);
        if self.painted == Some(key) {
            return Ok(true);
        }
        for slot in 0..8 {
            let id = OverlayId(slot);
            if deleted & (1 << slot) != 0 {
                self.marks.remove(id)
            }
            self.marks.hide(
                id,
                hidden & (1 << slot) != 0 || (matches!(slot, 1 | 2) && !style.pointer),
            );
        }
        unsafe {
            SetLayeredWindowAttributes(
                self.hwnd,
                COLORREF(0),
                style.opacity,
                LWA_COLORKEY | LWA_ALPHA,
            )
            .map_err(|_| ERR)?;
            let dc = GetDC(Some(self.hwnd));
            if dc.0.is_null() {
                return Err(ERR);
            }
            let clip = RECT {
                left: 0,
                top: 0,
                right: r.width as _,
                bottom: r.height as _,
            };
            let mut ok = FillRect(dc, &clip, HBRUSH(GetStockObject(BLACK_BRUSH).0)) != 0;
            if orbit.is_some() {
                ok &= ExcludeClipRect(
                    dc,
                    exclude.left - r.x,
                    exclude.top - r.y,
                    exclude.right - r.x,
                    exclude.bottom - r.y,
                )
                .0 != ERROR;
            }
            for (_, mark) in paint_order(&self.marks) {
                ok &= paint(dc, mark, style, self.scope.dpi);
            }
            ok &= GdiFlush().as_bool();
            ReleaseDC(Some(self.hwnd), dc);
            if !ok {
                return Err(ERR);
            }
        }
        self.painted = Some(key);
        Ok(true)
    }
}

unsafe fn paint(dc: HDC, mark: &Mark, style: Appearance, dpi: u32) -> bool {
    let unit = |v: i32| ((v * dpi.clamp(48, 768) as i32 + 48) / 96).max(1);
    let width = if matches!(mark, Mark::Shape(Annotation::Highlight { .. })) {
        3 * style.width
    } else {
        style.width
    };
    let pen = CreatePen(PS_SOLID, unit(width), COLORREF(style.color));
    if pen.0.is_null() {
        return false;
    }
    let old = SelectObject(dc, pen.into());
    let brush = SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
    let done = match mark {
        Mark::Circle(b)
        | Mark::Shape(Annotation::Outline { bounds: b } | Annotation::Highlight { bounds: b }) => {
            let (x, y, a, bottom) = (b.x, b.y, b.x + b.width as i32, b.y + b.height as i32);
            if matches!(mark, Mark::Circle(_)) {
                Ellipse(dc, x, y, a, bottom)
            } else {
                Rectangle(dc, x, y, a, bottom)
            }
        }
        Mark::Shape(Annotation::Text { at, text }) => {
            SetBkColor(dc, COLORREF(0x342318));
            SetTextColor(dc, COLORREF(0xffffff));
            let font = CreateFontW(
                -unit(12 + style.width),
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let prev = SelectObject(dc, font.into());
            let ok = TextOutW(dc, at.x, at.y, &text.encode_utf16().collect::<Vec<_>>());
            SelectObject(dc, prev);
            let _ = DeleteObject(font.into());
            ok
        }
        Mark::Shape(Annotation::Stroke { points }) => Polyline(
            dc,
            &points
                .iter()
                .map(|p| POINT { x: p.x, y: p.y })
                .collect::<Vec<_>>(),
        ),
        Mark::Shape(Annotation::Arrow { from, to }) => {
            let tip = POINT { x: to.x, y: to.y };
            let angle = ((from.y - to.y) as f64).atan2((from.x - to.x) as f64);
            let wing = |d: f64| POINT {
                x: to.x + ((angle + d).cos() * unit(15) as f64) as i32,
                y: to.y + ((angle + d).sin() * unit(15) as f64) as i32,
            };
            Polyline(
                dc,
                &[
                    POINT {
                        x: from.x,
                        y: from.y,
                    },
                    tip,
                    wing(-0.55),
                    tip,
                    wing(0.55),
                ],
            )
        }
    };
    SelectObject(dc, old);
    SelectObject(dc, brush);
    let _ = DeleteObject(pen.into());
    done.as_bool()
}

pub fn show(window: &Window, p: &Step, frame: &ScreenFrame, stop: &StopToken) -> Fallible<()> {
    show_many(window, std::slice::from_ref(p), frame, stop)
}

/// Called by the worker only after validating all steps as Draw effects
/// against the same approved observation. Never changes the target.
pub(super) fn show_many(
    window: &Window,
    steps: &[Step],
    frame: &ScreenFrame,
    stop: &StopToken,
) -> Fallible<()> {
    display(window, steps, frame, stop, Duration::from_secs(8), None)
}

fn action_cue(scope: &super::agent::Scope, p: &Step) -> Fallible<Step> {
    if !matches!(scope.validate(p)?, super::agent::Effect::Input)
        || !matches!(
            p.operation,
            Op::Click | Op::DoubleClick | Op::Scroll | Op::Move | Op::Drag
        )
    {
        return Err("No validated pointer coordinate for this action.");
    }
    // No argument text is copied. Keep badge and pointer on the source
    // pixel, and do not draw key/type actions at an invented coordinate.
    Ok(Step {
        operation: Op::Label,
        text: format!("Preview · {:?}", p.operation),
        end_x: 0,
        end_y: 0,
        evidence: "mark".into(),
        ..p.clone()
    })
}

/// Worker-only. Requires the same already-approved observation and separate
/// guidance authorization. Returning Ok never admits or verifies dispatch.
/// Recheck scope, freshness, focus and cancellation afterwards in the driver.
#[allow(dead_code)] // C1 hooks this after the lanes are merged.
pub(super) fn preview_action(
    window: &Window,
    scope: &super::agent::Scope,
    p: &Step,
    frame: &ScreenFrame,
    stop: &StopToken,
) -> Fallible<()> {
    stop.check()?;
    if (scope.width, scope.height) != (frame.width as i32, frame.height as i32) {
        return Err(STALE);
    }
    let cue = action_cue(scope, p)?;
    let enabled = CURRENT.with_borrow(|g| g.0.lock().is_ok_and(|c| c.style.pointer && !c.clear));
    if !enabled {
        return stop.check();
    }
    display(
        window,
        &[cue],
        frame,
        stop,
        Duration::from_millis(400),
        None,
    )
}

/// A local UIA guide is bound to a unique visible label and its exact
/// rectangle. Check those facts throughout display. Independent animations
/// elsewhere in the window have no bearing on this non-interactive marker.
/// Pixel-derived marks and all action previews still require an exact frame.
#[cfg(test)]
pub(super) fn show_label(
    window: &Window,
    step: &Step,
    frame: &ScreenFrame,
    stop: &StopToken,
    name: &str,
    rect: Rect,
) -> Fallible<()> {
    display(
        window,
        std::slice::from_ref(step),
        frame,
        stop,
        Duration::from_secs(8),
        Some((name, rect)),
    )
}
fn display(
    window: &Window,
    steps: &[Step],
    frame: &ScreenFrame,
    stop: &StopToken,
    duration: Duration,
    label: Option<(&str, Rect)>,
) -> Fallible<()> {
    stop.check()?;
    let matches_source = |token: &StopToken| -> Fallible<bool> {
        let Some((name, rect)) = label else {
            return Ok(&window.capture(token)? == frame);
        };
        use windows::Win32::UI::Accessibility::{UIA_ButtonControlTypeId, UIA_TextControlTypeId};
        let mut items = window.items(token, UIA_TextControlTypeId)?;
        items.extend(window.items(token, UIA_ButtonControlTypeId)?);
        let mut hits = items.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name));
        Ok(hits.next().is_some_and(|(_, r)| *r == rect) && hits.next().is_none())
    };
    let p = steps.first().ok_or(ERR)?;
    if (p.target != window.name() && p.target != format!("window-{}-{}", p.job, window.root.0))
        || (frame.width, frame.height) != (window.rect.width, window.rect.height)
        || !matches_source(stop)?
    {
        return Err(STALE);
    }
    let layer = Layer::open(window, steps, stop)?;
    let start = Instant::now();
    guard_layer(
        layer,
        stop,
        |layer| {
            if super::native::foreground() != window.root {
                return Err(STALE);
            }
            if start.elapsed() >= duration {
                return Ok(false);
            }
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    stop.check()?;
                    if msg.message == WM_PAINT {
                        layer.painted = None
                    }
                    DispatchMessageW(&msg);
                }
            }
            if !layer.refresh()? {
                return Err("Guidance cleared");
            }
            Ok(true)
        },
        |token| {
            use windows::Win32::System::Com::*;
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .map_err(|_| ERR)?;
            let result = (|| {
                while start.elapsed() < duration {
                    for _ in 0..7 {
                        token.check()?;
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if !matches_source(token)? {
                        return Err(STALE);
                    }
                }
                Ok(())
            })();
            unsafe { CoUninitialize() }
            result
        },
    )
}

// Keep the HWND on its creating thread. Blocking UIA/PrintWindow calls
// must never own its lifetime. Joining is still required before returning.
fn guard_layer<L>(
    mut layer: L,
    stop: &StopToken,
    mut refresh: impl FnMut(&mut L) -> Fallible<bool>,
    verify: impl FnOnce(&StopToken) -> Fallible<()> + Send,
) -> Fallible<()> {
    let cancel = stop.child();
    std::thread::scope(|scope| {
        let monitor = std::thread::Builder::new()
            .name("orbit-mark-check".into())
            .spawn_scoped(scope, || verify(&cancel))
            .map_err(|_| ERR)?;
        let result = loop {
            if let Err(e) = stop.check() {
                break Err(e);
            }
            if monitor.is_finished() {
                break Ok(());
            }
            match refresh(&mut layer) {
                Ok(true) => std::thread::sleep(Duration::from_millis(8)),
                Ok(false) => break Ok(()),
                Err(e) => break Err(e),
            }
        };
        drop(layer);
        if result.is_err() {
            cancel.request_stop();
        }
        let checked = monitor.join().map_err(|_| ERR)?;
        stop.check()?;
        result.and(checked)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_layer_never_activates_or_receives_hits() {
        assert!(
            STYLE.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
        );
    }
    #[test]
    fn marker_tip_stays_on_physical_pixel_even_at_negative_display_origin() {
        let rect = orbit_desktop::screen::Rect {
            x: -1200,
            y: -20,
            width: 640,
            height: 480,
        };
        assert_eq!(marker_tip(rect, 639, 479), Some((-561, 459)));
        assert_eq!(marker_tip(rect, 640, 10), None);
        assert_eq!(marker_tip(rect, 10, -1), None);
    }
}

#[cfg(test)]
#[test]
fn multiple_marks_share_one_observation_and_reject_mixed_revisions() {
    let scope = MarkScope {
        window: WindowId(5),
        monitor: orbit_desktop::screen::DisplayId(2),
        job: 9,
        revision: 4,
        dpi: 144,
        bounds: Rect {
            x: -900,
            y: 10,
            width: 800,
            height: 600,
        },
    };
    let step = Step {
        version: 1,
        job: 9,
        observation: 4,
        target: "window-9-5".into(),
        operation: Op::Label,
        x: 20,
        y: 20,
        end_x: 0,
        end_y: 0,
        text: "A".into(),
        evidence: "mark".into(),
        precondition: "current".into(),
    };
    let mut b = Step {
        x: 200,
        text: "B".into(),
        ..step.clone()
    };
    let set = batch(scope, &[step.clone(), b.clone()]).unwrap();
    assert_eq!(set.visible().count(), 4);
    // The pointer tip coincides with the label's first pixel. Neither the
    // pointer nor its badge may paint over the requested text.
    let order: Vec<_> = paint_order(&set).map(|(id, _)| id.0).collect();
    assert_eq!(order, [1, 2, 0, 3]);
    b.observation = 3;
    assert!(batch(scope, &[step, b]).is_err());
}

#[cfg(test)]
#[test]
fn action_preview_is_draw_only_and_cannot_reuse_a_stale_point() {
    use super::agent::{Effect, Mode, Scope};
    let scope = Scope {
        job: 5,
        revision: 4,
        target: "window-5-7".into(),
        mode: Mode::Navigate,
        width: 50,
        height: 40,
    };
    let step = Step {
        version: 1,
        job: 5,
        observation: 4,
        target: scope.target.clone(),
        operation: Op::Click,
        x: 49,
        y: 39,
        end_x: 0,
        end_y: 0,
        text: String::new(),
        evidence: "changed".into(),
        precondition: "current".into(),
    };
    let cue = action_cue(&scope, &step).unwrap();
    assert_eq!((cue.x, cue.y), (49, 39));
    assert!(matches!(
        Scope {
            mode: Mode::Guide,
            ..scope.clone()
        }
        .validate(&cue),
        Ok(Effect::Draw)
    ));
    assert!(scope.validate(&cue).is_err());
    assert!(action_cue(
        &scope,
        &Step {
            observation: 5,
            ..step.clone()
        }
    )
    .is_err());
    assert!(action_cue(&scope, &Step { x: 50, ..step }).is_err());
}

#[cfg(test)]
#[test]
fn stop_retires_layer_before_a_stalled_recheck_can_finish() {
    use std::sync::mpsc;
    struct Visible(mpsc::Sender<()>);
    impl Drop for Visible {
        fn drop(&mut self) {
            self.0.send(()).unwrap();
        }
    }
    let stop = StopToken::default();
    let signal = stop.clone();
    let (retired, rx) = mpsc::channel();
    let seen = std::sync::atomic::AtomicBool::new(false);
    let observed = &seen;
    let result = guard_layer(
        Visible(retired),
        &stop,
        |_| Ok(true),
        move |_| {
            signal.request_stop();
            rx.recv_timeout(Duration::from_secs(2))
                .expect("layer must drop before the monitor joins");
            observed.store(true, std::sync::atomic::Ordering::Release);
            Ok(())
        },
    );
    assert_eq!(result, Err("Stop requested"));
    assert!(seen.load(std::sync::atomic::Ordering::Acquire));
}

// A transparent, non-activating native visual. Never takes the physical mouse.
struct Sprite {
    hwnd: HWND,
    scale: i32,
    x: i32,
    y: i32,
    label: String,
}
impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            if DestroyWindow(self.hwnd).is_err() {
                super::core_live::coordinator().cleanup_failure();
            }
        }
    }
}
thread_local! {static LAST_TIP:std::cell::Cell<Option<(i32,i32)>>=const{std::cell::Cell::new(None)};}

use std::sync::mpsc::{self, Receiver, SyncSender};
enum Motion {
    Ready,
    Pulse,
    Drag(i32, i32, bool),
}
/// The presentation thread owns and destroys its HWND. Preparation may
/// overlap approach, but no dispatch proceeds until the hotspot is ready.
pub(super) struct Cursor {
    command: Option<SyncSender<Motion>>,
    ack: Receiver<()>,
    thread: Option<std::thread::JoinHandle<Fallible<()>>>,
    tip: (i32, i32),
}
impl Drop for Cursor {
    fn drop(&mut self) {
        self.command.take();
        if self.thread.take().unwrap().join().is_err() {
            super::core_live::coordinator().cleanup_failure()
        }
    }
}
impl Cursor {
    pub fn approach(w: &Window, p: &Step, stop: &StopToken, activity: u32) -> Fallible<Self> {
        Self::at(w, p.operation, p.x, p.y, &p.text, stop, activity)
    }
    pub fn typing(w: &Window, stop: &StopToken, activity: u32) -> Fallible<Self> {
        Self::at(w, Op::Type, 0, 0, "", stop, activity)
    }
    fn at(
        w: &Window,
        operation: Op,
        x: i32,
        y: i32,
        text: &str,
        stop: &StopToken,
        activity: u32,
    ) -> Fallible<Self> {
        w.current(stop)?;
        let (x, y) = match operation {
            Op::Key | Op::Type | Op::Switch | Op::OpenApp | Op::NewFolder => {
                let r = super::native::bounds(w.edit)?;
                if !w.rect.contains_rect(r) {
                    return Err(STALE);
                }
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as _,
                    ..Default::default()
                };
                unsafe { GetGUIThreadInfo(0, &mut info) }.map_err(|_| STALE)?;
                let mut pt = POINT {
                    x: info.rcCaret.left,
                    y: info.rcCaret.top,
                };
                if info.hwndCaret == handle(w.edit)
                    && unsafe { ClientToScreen(info.hwndCaret, &mut pt) }.as_bool()
                    && r.contains(Point { x: pt.x, y: pt.y })
                {
                    (pt.x, pt.y)
                } else {
                    (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
                }
            }
            _ => marker_tip(w.rect, x, y).ok_or(STALE)?,
        };
        let label = match operation {
            Op::Type | Op::Fill => "Typing",
            Op::Key if text.starts_with("Shift+") || text == "Ctrl+A" => "Selection",
            Op::Key => "Keyboard",
            Op::Invoke => "Invoke",
            Op::Select => "Select",
            Op::Scroll => "Scroll",
            Op::Move => "Hover",
            Op::Switch => "Switch",
            Op::OpenApp => "Open app",
            Op::Drag => "Drag start",
            Op::DoubleClick => "Double click",
            Op::RightClick => "Right click",
            Op::Focus => "Focus",
            Op::NewFolder => "New folder",
            Op::Click => "Click",
            _ => "Target",
        };
        let scale = unsafe { GetDpiForWindow(handle(w.root)) } as i32;
        if !(48..=768).contains(&scale) {
            return Err(STALE);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let (ready, ack) = mpsc::sync_channel(1);
        let from = LAST_TIP
            .get()
            .unwrap_or((x.saturating_sub(scale), y.saturating_add(scale / 2)));
        let w = w.clone();
        let stop = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut sprite = Sprite::new(x, y, scale, label)?;
            let start = Instant::now();
            loop {
                w.current(&stop)?;
                if super::control::interaction()? != activity {
                    return Err(STALE);
                }
                let t = (start.elapsed().as_secs_f64() / 0.085).min(1.);
                let t = 1. - (1. - t).powi(3);
                sprite.x = (from.0 as f64 + (x as f64 - from.0 as f64) * t).round() as i32;
                sprite.y = (from.1 as f64 + (y as f64 - from.1 as f64) * t).round() as i32;
                sprite.paint(false)?;
                if t >= 1. {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            super::perf::elapsed("cursor", start);
            loop {
                w.current(&stop)?;
                if super::control::interaction()? != activity {
                    return Err(STALE);
                }
                let command = match rx.recv_timeout(Duration::from_millis(12)) {
                    Ok(v) => v,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => return Ok(()),
                };
                w.current(&stop)?;
                if super::control::interaction()? != activity {
                    return Err(STALE);
                }
                if let Motion::Drag(dx, dy, drop) = command {
                    (sprite.x, sprite.y) = marker_tip(w.rect, dx, dy).ok_or(STALE)?;
                    sprite.label = if drop {
                        "Orbit  ·  Drop"
                    } else {
                        "Orbit  ·  Dragging"
                    }
                    .into();
                }
                if !matches!(command, Motion::Ready) {
                    sprite.paint(true)?;
                }
                ready.send(()).map_err(|_| STALE)?;
            }
        });
        Ok(Self {
            command: Some(tx),
            ack,
            thread: Some(thread),
            tip: (x, y),
        })
    }
    fn present(&self, motion: Motion) -> Fallible<()> {
        let _wait = super::perf::span("cursor wait");
        self.command
            .as_ref()
            .ok_or(STALE)?
            .try_send(motion)
            .map_err(|_| STALE)?;
        self.ack
            .recv_timeout(Duration::from_millis(400))
            .map_err(|_| STALE)
    }
    pub fn ready(&self) -> Fallible<()> {
        self.present(Motion::Ready)
    }
    pub fn pulse(&self) -> Fallible<()> {
        self.present(Motion::Pulse)?;
        LAST_TIP.set(Some(self.tip));
        Ok(())
    }
    pub fn track(&self, w: &Window, x: i32, y: i32, drop: bool) -> Fallible<()> {
        self.present(Motion::Drag(x, y, drop))?;
        LAST_TIP.set(marker_tip(w.rect, x, y));
        Ok(())
    }
}
impl Sprite {
    fn new(x: i32, y: i32, scale: i32, label: &str) -> Fallible<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                STYLE,
                w!("STATIC"),
                w!("Orbit Agent Cursor"),
                WS_POPUP,
                x,
                y,
                scale * 2,
                scale,
                None,
                None,
                None,
                None,
            )
        }
        .map_err(|_| ERR)?;
        let cursor = Self {
            hwnd,
            scale,
            x,
            y,
            label: format!("Orbit  ·  {label}"),
        };
        unsafe {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_COLORKEY).map_err(|_| ERR)?;
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
        }
        Ok(cursor)
    }
    fn paint(&self, active: bool) -> Fallible<()> {
        let k = |n: i32| n * self.scale / 96;
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                self.x - k(24),
                self.y - k(24),
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            )
            .map_err(|_| ERR)?;
            let dc = GetDC(Some(self.hwnd));
            if dc.0.is_null() {
                return Err(ERR);
            }
            let result = self.render(dc, active, true);
            ReleaseDC(Some(self.hwnd), dc);
            result
        }
    }
    unsafe fn render(&self, dc: HDC, active: bool, clear: bool) -> Fallible<()> {
        let k = |n: i32| n * self.scale / 96;
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, COLORREF(0));
        if clear {
            FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: k(192),
                    bottom: k(96),
                },
                HBRUSH(GetStockObject(DC_BRUSH).0),
            );
        }
        let ink = COLORREF(0x432211);
        let blue = if active {
            COLORREF(0x88f8a4)
        } else {
            COLORREF(0xffdc55)
        };
        SetDCPenColor(dc, ink);
        let r = k(if active { 21 } else { 13 });
        let center = k(24);
        SetDCBrushColor(dc, blue);
        let _ = Ellipse(dc, center - r, center - r, center + r, center + r);
        SetDCBrushColor(dc, ink);
        let _ = Ellipse(dc, k(17), k(17), k(31), k(31));
        SetDCBrushColor(dc, COLORREF(0xffffff));
        let _ = Polygon(
            dc,
            &[(24, 24), (32, 54), (38, 43), (51, 40)].map(|(x, y)| POINT { x: k(x), y: k(y) }),
        );
        SetDCBrushColor(dc, ink);
        SetDCPenColor(dc, blue);
        let _ = RoundRect(dc, k(39), k(48), k(190), k(77), k(18), k(18));
        SetTextColor(dc, COLORREF(0xffffff));
        SetBkMode(dc, TRANSPARENT);
        let mut label: Vec<u16> = self.label.encode_utf16().collect();
        let mut r = RECT {
            left: k(40),
            top: k(48),
            right: k(188),
            bottom: k(77),
        };
        let font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        let result = DrawTextW(
            dc,
            &mut label,
            &mut r,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        SelectObject(dc, font);
        SelectObject(dc, brush);
        SelectObject(dc, pen);
        let ok = GdiFlush().as_bool();

        if result == 0 || !ok {
            return Err(ERR);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "cursor_fixture.rs"]
mod cursor_fixture;
