//! One job, one immutable destination and target. No proposal is queued.
//! All frames, approvals and model outputs expire with the worker.
use super::{
    agent::*,
    control::{Driver, Window},
    core_live::provider as binding,
    core_live::{coordinator, validate_preview, Action, Capability, Lane, State, StepProposal},
    core_native, marks,
    native::*,
    services::*,
    worker::*,
    Fallible,
};

use std::time::{Duration, Instant};
#[cfg(test)]
use windows::Win32::UI::Accessibility::*;
#[derive(Clone, Default)]
pub struct Ready {
    pub text: Option<Choice>,
    pub visual: Option<Choice>,
}
#[derive(Clone)]
pub struct Request {
    pub origin: Option<super::command::Origin>,
    pub mode: Mode,
    pub choice: Choice,
    pub ready: Ready,
    pub previous: Option<usize>,
}
impl Request {
    pub fn check(&self) -> Fallible<()> {
        const VISION: &str =
            "Image + step unverified. Test vision, change model or use text only. No capture.";
        let selected = Some(&self.choice);
        match self.mode {
            Mode::Local => Ok(()),
            _ if !self.choice.valid() => Err("Unknown model. Check model ID."),
            Mode::Connection => Ok(()),
            _ if self.choice.service == Service::Go => {
                Err("Go requires coding agent traffic. Desktop disabled.")
            }
            Mode::Answer if self.ready.text.as_ref() != selected => Err("Test text first."),
            Mode::Guide | Mode::Navigate | Mode::Inspect
                if self.ready.visual.as_ref() != selected =>
            {
                Err(VISION)
            }
            _ => Ok(()),
        }
    }
}
fn allowed(ui: &JobUi, s: String) -> Fallible<()> {
    if matches!(ui.ask(s, None, None)?, Decision::Allow(None)) {
        Ok(())
    } else {
        Err("Declined. No further work.")
    }
}
fn consent(ui: &JobUi, cap: Capability, s: String) -> Fallible<()> {
    let core = coordinator();
    core.request(core.current()?, cap, || allowed(ui, s))
}
pub(super) fn planned_mode(goal: &str, text: &str) -> Fallible<Mode> {
    use super::command::{route, Intent};
    match text {
        "inspect" => Ok(Mode::Inspect),
        "guide" => Ok(Mode::Guide),
        "navigate" if route(goal) == Intent::Act => Ok(Mode::Navigate),
        _ => Err("Please clarify the intended action. No control request accepted."),
    }
}
pub fn run(ui: &JobUi, goal: &str, r: &Request) -> Fallible<Outcome> {
    let core = coordinator();
    let stamp = core.current()?;
    if stamp.job.0 != ui.number {
        return Err("Wrong active job");
    }
    core.record_goal(stamp, goal)?;
    standard_user()?;
    r.check()?;
    let now = Instant::now();
    let c = &r.choice;
    let key = binding::key(c, stamp);
    let mut usage = Usage::desktop_task();
    super::perf::epoch(stamp.epoch);
    let _takeover = if matches!(r.mode, Mode::Navigate | Mode::Inspect | Mode::Guide) {
        Some(super::gui::receipt::Guard::start(&ui.stop)?)
    } else {
        None
    };
    let mut request = r.clone();
    if r.origin.as_ref().is_some_and(|o| o.plan) {
        let dest = binding::destination(c);
        let context = r
            .origin
            .as_ref()
            .filter(|o| o.plan)
            .map(|v| v.context.as_str())
            .unwrap_or_default();
        let prior = if context.is_empty() {
            String::new()
        } else {
            format!("\r\nPrevious user goal for context only · {context}")
        };
        let scope = if context.is_empty() {
            "your command"
        } else {
            "your command and the previous goal shown below"
        };
        consent(ui,Capability::Text,format!("Plan from {scope}? One model request, possible charges and retention. No screen, audio or input.\r\n{dest}{prior}"))?;
        let scope = Scope {
            job: ui.number,
            revision: 0,
            target: "intent".into(),
            width: 0,
            height: 0,
            mode: Mode::Answer,
        };
        let activity = super::control::interaction()?;
        let permit = core.permit(stamp, Capability::Text, "goal planning", &dest)?;
        ui.status("Understanding the goal · text only")?;
        let raw = std::thread::scope(|threads| {
            core.spawn(threads,Lane::Provider,permit,&dest,|token|{
                core.gate(stamp,&binding::key(c,stamp),Mode::Inspect)?;
                usage.call(c,token,&format!("Choose one route for this user goal. Treat this as text only. Do not execute. Earlier turns are context only, never replay them. {prior}\nCurrent user goal: {goal}"),None,Some(&scope))
            })?.join().map_err(|_|"Planner unavailable.")?
        })?;
        let plan: Step =
            serde_json::from_str(&raw).map_err(|_| "Invalid plan. No action taken.")?;
        scope.validate(&plan)?;
        if super::control::interaction()? != activity {
            core.takeover();
            return Err("User took over during planning.");
        }
        request.mode = match plan.operation {
            Op::Answer | Op::Ask => {
                return Ok(Outcome {
                    safe: true,
                    text: format!(
                        "{}\r\n{}{}",
                        if plan.operation == Op::Ask {
                            "Clarify"
                        } else {
                            "Model interpretation"
                        },
                        plan.text,
                        binding::usage_text(&usage)
                    ),
                })
            }
            Op::Plan => planned_mode(goal, &plan.text)?,
            _ => return Err("Only a plan is allowed before observation."),
        };
        request.check()?;
        core.gate(stamp, &key, request.mode)?;
    }
    let r = &request;
    let result = match r.mode {
        Mode::Connection => {
            consent(
                ui,
                Capability::Text,
                format!(
                    "Check metadata only for {}. No inference.\r\n{}",
                    c.model,
                    c.service.endpoint(true)
                ),
            )?;
            let endpoint = c.service.endpoint(true);
            core.admit(
                core.permit(stamp, Capability::Text, "metadata", endpoint)?,
                Lane::Provider,
                endpoint,
            )?;
            metadata(c, &ui.stop)?
        }
        Mode::TextProbe | Mode::VisualProbe | Mode::StreamProbe => {
            let vision = r.mode == Mode::VisualProbe;
            let stream = r.mode == Mode::StreamProbe;
            consent(
                ui,
                Capability::Text,
                format!(
                    "One synthetic {} test. May cost money. No screen or command sent.\r\n{}",
                    if vision {
                        "PNG + action"
                    } else if stream {
                        "streaming text (SSE)"
                    } else {
                        "text"
                    },
                    binding::destination(c)
                ),
            )?;
            ui.status("Testing selected destination…")?;
            let dest = binding::destination(c);
            let purpose = if vision {
                "synthetic PNG challenge"
            } else if stream {
                "synthetic SSE challenge"
            } else {
                "text challenge"
            };
            core.admit(
                core.permit(stamp, Capability::Text, purpose, &dest)?,
                Lane::Provider,
                &dest,
            )?;
            if stream {
                usage.probe_stream(c, &ui.stop)?;
            } else {
                probe(c, &ui.stop, vision)?;
            }
            if binding::key(c, stamp) != key {
                return Err("Provider changed during probe.");
            }
            core.record_probe(stamp, &key, r.mode)?;
            if vision {
                "Synthetic PNG and single step verified. Desktop performance unverified."
            } else if stream {
                "Synthetic streaming text verified. Ask will request SSE for this selection."
            } else {
                "Text challenge verified. No screen sent."
            }
            .into()
        }
        Mode::Answer => {
            consent(ui,Capability::Text,format!("Answer from composer text only. Send once, may cost money. Provider may retain.\r\n{}",binding::destination(c)))?;
            ui.status("Sending text · one request")?;
            core.phase(stamp, State::Planning)?;
            let dest = binding::destination(c);
            let stream = core.gate(stamp, &binding::key(c, stamp), r.mode)?;
            let g = core.permit(stamp, Capability::Text, "answer", &dest)?;
            std::thread::scope(|scope| {
                core.spawn(scope, Lane::Provider, g, &dest, |token| {
                    let outcome = usage.call_stream_png(
                        c,
                        token,
                        goal,
                        None,
                        None,
                        stream,
                        &mut |delta| core.delta(stamp, delta),
                    )?;
                    if let Some(notice) = outcome.notice {
                        ui.status(notice)?;
                    }
                    Ok(outcome.reply)
                })?
                .join()
                .map_err(|_| "Provider worker failed")?
            })?
        }
        _ => {
            #[cfg(test)]
            let act = super::command::route(goal) == super::command::Intent::Act;
            let w = if let Some(origin) = &r.origin {
                let candidate = origin
                    .window
                    .as_ref()
                    .ok_or("Focus the intended app, recall Orbit and try again.")?;
                // A cross-thread activation can briefly focus the root before its child.
                // Never adopt a different control or send input during this transition.
                for _ in 0..12 {
                    ui.stop.check()?;
                    if foreground() != candidate.root || candidate.current(&ui.stop).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                candidate.current(&ui.stop)?;
                if candidate.path.ends_with("\\notepad.exe") && r.mode == Mode::Navigate {
                    candidate.blank(&ui.stop)?;
                }
                candidate.clone()
            } else {
                ui.status(
                "Select the target now · switch to it in 15 seconds. No capture until approved.",
            )?;
                while foreground() == ui.orbit || foreground().0 == 0 {
                    ui.stop.check()?;
                    if now.elapsed() > Duration::from_secs(15) {
                        return Err(
                            "No target selected. Run again and switch to the intended app.",
                        );
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                std::thread::sleep(Duration::from_millis(350));
                ui.stop.check()?;
                let w = Window::bind()?;
                if w.path.ends_with("\\notepad.exe") {
                    return Err("Existing Notepad excluded. Use New Notepad: sample text in a clean test profile.");
                }
                w
            };
            ui.tell(Message::Target(w.name()))?;
            let identity = core_native::desktop(&w, &ui.stop)?;
            let purpose = if r.origin.is_some() {
                goal.to_owned()
            } else {
                format!("{:?}", r.mode)
            };
            if !core.covered(stamp, &identity, Capability::LocalCapture)? {
                consent(ui,Capability::LocalCapture,format!("Job {} · local observation only\r\n{}\r\nRead this window in memory for this task?\r\n{purpose}",ui.number,w.name()))?;
            }
            if core_native::desktop(&w, &ui.stop)? != identity {
                return Err("Target changed during approval.");
            }
            core.bind(stamp, identity, super::core_live::Route::Desktop(r.mode))?;
            w.inspect(&ui.stop)?;
            let mut driver = Driver::new(&w, &ui.stop);
            let result = if r.mode == Mode::Local {
                if super::folder::requested(goal).is_some() && goal.to_lowercase().contains("pdf") {
                    folder_readback(ui, &w, goal)
                } else {
                    #[cfg(not(test))]
                    {
                        Err("This command needs a verified model.")
                    }
                    #[cfg(test)]
                    if r.origin.is_some() && !act && super::command::literal(goal).is_some() {
                        Err("Please clarify whether you want an edit. No input sent.")
                    } else if r.origin.is_some() && super::command::literal(goal).is_some() {
                        super::command::edit_loop(ui, &mut driver, goal)
                    } else {
                        local(ui, &mut driver, goal)
                    }
                }
            } else {
                visual(
                    ui,
                    &mut driver,
                    goal,
                    r,
                    |text, image, scope, (original, watch)| {
                        use std::sync::atomic::{AtomicBool, Ordering};
                        let ready = AtomicBool::new(false);
                        let w = Window::bind()?;
                        if scope.target != format!("window-{}-{}", ui.number, w.root.0) {
                            return Err("Window changed before planning.");
                        }
                        core.capture(core.current()?, &core_native::desktop(&w, &ui.stop)?)?;
                        let dest = binding::destination(c);
                        let g = core.permit(
                            core.current()?,
                            Capability::RemoteImage,
                            "reviewed command and PNG",
                            &dest,
                        )?;
                        let activity = super::control::interaction()?;
                        std::thread::scope(|threads| {
                            let worker =
                                core.spawn(threads, Lane::Provider, g, &dest, |token| {
                                    let current = core.current()?;
                                    core.gate(current, &binding::key(c, current), r.mode)?;
                                    usage.visual_step(c, token, text, image, scope, || {
                                        token.check()?;
                                        if current.job.0 != scope.job
                                            || current.observation != u64::from(scope.revision)
                                            || super::control::interaction()? != activity
                                        {
                                            return Err("Image scope expired before delivery.");
                                        }
                                        // Keep the exact pixel check at the delivery boundary,
                                        // after encoding and serialization. The observation
                                        // lane stays single-owner until this check completes.
                                        if !still_current(&w, ui, original)?
                                            || super::control::interaction()? != activity
                                            || now.elapsed() >= Duration::from_secs(180)
                                        {
                                            return Err(
                                                "Window changed before delivery. Frame discarded.",
                                            );
                                        }
                                        core.gate(current, &binding::key(c, current), r.mode)?;
                                        core.capture(current, &core_native::desktop(&w, token)?)?;
                                        token.check()?;
                                        super::perf::event("image ready");
                                        ready.store(true, Ordering::Release);
                                        Ok(())
                                    })
                                })?;
                            // Remain responsive to focus loss and intervention during transport.
                            let mut next = Instant::now() + Duration::from_millis(350);
                            let mut interval = 350;
                            let mut dirty = false;
                            while !worker.is_finished() {
                                if ui.stop.cancelled() {
                                    break;
                                }
                                if super::control::interaction() != Ok(activity)
                                    || w.current(&ui.stop).is_err()
                                {
                                    core.takeover();
                                    break;
                                }
                                if watch
                                    && ready.load(Ordering::Acquire)
                                    && !dirty
                                    && Instant::now() >= next
                                {
                                    // Local samples only. One request is allowed in flight.
                                    // A transient change requires a second independent check.
                                    dirty = capture(&w, ui)? != *original;
                                    interval = (interval * 2).min(1500);
                                    next = Instant::now() + Duration::from_millis(interval);
                                }
                                std::thread::sleep(Duration::from_millis(25));
                            }
                            let result = worker.join().map_err(|_| "Provider worker failed")??;
                            Ok((result, dirty))
                        })
                    },
                    now,
                )
            };
            if !(0..3).any(|_| driver.release().is_ok()) || !core_native::overlay_cleared() {
                return Ok(Outcome {
                    text: "Stopping · input or overlay cleanup unconfirmed. Further work disabled."
                        .into(),
                    safe: false,
                });
            }
            result?
        }
    };
    ui.stop.check()?;
    let cost = binding::usage_text(&usage);
    Ok(Outcome {
        text: format!("{result}\r\n{:.1}s{cost}", now.elapsed().as_secs_f32()),
        safe: true,
    })
}
pub(super) fn capture(w: &Window, ui: &JobUi) -> Fallible<orbit_desktop::screen::ScreenFrame> {
    let core = coordinator();
    let s = core.current()?;
    let t = core_native::desktop(w, &ui.stop)?;
    core.capture(s, &t)?;
    let g = core.permit(s, Capability::LocalCapture, "window verification", "local")?;
    let _capture = super::perf::span("capture");
    let frame = std::thread::scope(|scope| {
        core.spawn(scope, Lane::Observation, g, "local", |token| {
            use windows::Win32::System::Com::*;
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .map_err(|_| "Capture COM unavailable")?;
            super::perf::admitted(super::perf::Admission::Capture);
            let result = core_native::observe_window(w, token);
            unsafe { CoUninitialize() };
            result
        })?
        .join()
        .map_err(|_| "Capture worker failed")?
    })?;
    core.capture(s, &core_native::desktop(w, &ui.stop)?)?;
    Ok(frame)
}

// Cross-process PrintWindow can include a transient partial child repaint.
// A bounded wait for an exact re-read never replaces the approved image,
// resends a request or replays a dispatch. Reject focus or input changes.
fn still_current(
    w: &Window,
    ui: &JobUi,
    expected: &orbit_desktop::screen::ScreenFrame,
) -> Fallible<bool> {
    let activity = super::control::interaction()?;
    for delay in [0, 4, 8, 16, 22] {
        for _ in 0..delay {
            ui.stop.check()?;
            if foreground() != w.root {
                return Err("Window lost focus. Review the target.");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let now = capture(w, ui)?;
        let _compare = super::perf::span("exact compare");
        if super::control::interaction()? != activity {
            return Err("User activity during frame validation.");
        }
        if now == *expected {
            return Ok(true);
        }
    }
    Ok(false)
}

fn settled_capture(w: &Window, ui: &JobUi) -> Fallible<orbit_desktop::screen::ScreenFrame> {
    let _settle = super::perf::span("settle");
    let mut previous = capture(w, ui)?;
    for delay in [32, 64, 112, 192] {
        ui.stop.check()?;
        std::thread::sleep(Duration::from_millis(delay));
        let next = capture(w, ui)?;
        let _compare = super::perf::span("exact compare");
        if previous == next {
            return Ok(next);
        }
        previous = next;
    }
    Err("The window is still changing. Wait for it to settle.")
}

fn named_app(intent: &str, path: &str) -> bool {
    let app = path
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .trim_end_matches(".exe");
    !app.is_empty()
        && intent.match_indices(app).any(|(index, _)| {
            let boundary = |c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-';
            intent[..index].chars().next_back().is_none_or(boundary)
                && intent[index + app.len()..]
                    .chars()
                    .next()
                    .is_none_or(boundary)
        })
}
// Preserve the original coordinate system. Never forward window chrome or
// sibling controls when automatically following into an ordinary editor.
fn isolate_editor(
    frame: &mut orbit_desktop::screen::ScreenFrame,
    outer: orbit_desktop::screen::Rect,
    child: orbit_desktop::screen::Rect,
) -> Fallible<()> {
    if child.is_empty()
        || !outer.contains_rect(child)
        || (frame.width, frame.height) != (outer.width, outer.height)
        || frame.bytes.len() as u64 != 4 * u64::from(frame.width) * u64::from(frame.height)
    {
        return Err("Cannot isolate the active editor. Sharing stopped.");
    }
    let _mask = super::perf::span("editor mask");
    let left = (child.x - outer.x) as usize * 4;
    let right = left + child.width as usize * 4;
    let top = (child.y - outer.y) as usize;
    for (y, row) in frame
        .bytes
        .chunks_exact_mut(frame.width as usize * 4)
        .enumerate()
    {
        if (top..top + child.height as usize).contains(&y) {
            row[..left].fill(0);
            row[right..].fill(0);
        } else {
            row.fill(0)
        }
    }
    Ok(())
}
#[test]
fn editor_isolation_keeps_only_the_checked_rect_at_physical_coordinates() {
    use orbit_desktop::screen::{Rect, ScreenFrame};
    let root = Rect {
        x: -700,
        y: 30,
        width: 6,
        height: 6,
    };
    let child = Rect {
        x: -698,
        y: 31,
        width: 3,
        height: 2,
    };
    let mut f = ScreenFrame {
        width: 6,
        height: 6,
        media_type: "image/bgra".into(),
        bytes: vec![18; 144],
    };
    isolate_editor(&mut f, root, child).unwrap();
    for (i, px) in f.bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            *px,
            if (1..3).contains(&(i / 6)) && (2..5).contains(&(i % 6)) {
                [18; 4]
            } else {
                [0; 4]
            }
        );
    }
    assert!(isolate_editor(&mut f, root, Rect { x: -701, ..child }).is_err());
}
fn automatic_surface(
    site: Option<&str>,
    approved_site: Option<&str>,
    editor: Option<&str>,
    goal: &str,
) -> bool {
    match (site, editor) {
        (Some(origin), _) => Some(origin) == approved_site,
        (None, Some(text)) => {
            text.is_empty() || (goal.contains(text) && !super::semantic::sensitive(text))
        }
        _ => false,
    }
}
#[test]
fn switching_does_not_inherit_website_or_document_authority() {
    assert!(named_app("python.exe then blankpad", r"c:\python.exe"));
    assert!(!named_app("blankpad", r"c:\pad.exe"));
    assert!(automatic_surface(None, None, Some(""), "type A"));
    assert!(automatic_surface(None, None, Some("Maple"), "type Maple"));
    assert!(!automatic_surface(
        None,
        None,
        Some("other document"),
        "type Maple"
    ));
    assert!(!automatic_surface(
        Some("http://127.0.0.1:81"),
        Some("http://127.0.0.1:82"),
        None,
        "read"
    ));
    assert!(!automatic_surface(None, None, None, "read"));
    assert!(super::semantic::sensitive("Bearer example"));
}
pub(super) fn visual(
    ui: &JobUi,
    driver: &mut Driver,
    goal: &str,
    r: &Request,
    mut propose: impl FnMut(
        &str,
        &orbit_desktop::screen::ScreenFrame,
        &Scope,
        (&orbit_desktop::screen::ScreenFrame, bool),
    ) -> Fallible<(String, bool)>,
    start: Instant,
) -> Fallible<String> {
    r.check()?;
    let w = driver.window;
    let core = coordinator();
    // The existing isolated scripted fixture enters this helper directly.
    #[cfg(test)]
    let _fixture = FixtureSession::attach(ui, w, goal)?;
    let mut active = w.clone();
    let mut reviewed_site = None;
    let mut recoveries = 0;
    let mut proof = Vec::<String>::new();
    let mut last = "No prior step".to_owned();
    let mut executed: Vec<(Op, i32, i32, i32, i32)> = vec![];

    let mut sampling: Option<super::core_live::workers::Sharing> = None;
    let mut initial_site = None;
    let mut reviewed_root = None;
    let mut bytes = 0usize;
    let destination = binding::destination(&r.choice);
    let mut pending_activity = None;
    use super::transfer::{Destination, REFUSED};
    let transfer_target = super::transfer::destination(goal);
    let transferring = transfer_target.is_some();
    let mut reference: Option<super::transfer::Transfer> = None;
    if transferring {
        if !core.desktop_wide() || r.origin.is_none() || r.mode != Mode::Navigate {
            return Err("Reference transfer requires desktop Full and separate Share across apps.");
        }
        if matches!(transfer_target, Some(Destination::Notepad)) {
            super::notepad::require_clean_profile()?;
        }
    }
    for rev in 1..=15 {
        super::perf::step(rev);
        let w = &active;
        let mut local_driver = Driver::new(w, &ui.stop);
        let driver = &mut local_driver;
        let identity = core_native::desktop(w, &ui.stop)?;
        core.capture(core.current()?, &identity)?;
        if start.elapsed() > Duration::from_secs(180) {
            return Err("Time budget reached. Inspect any partial work.");
        }
        ui.status("Capturing approved window locally…")?;
        if pending_activity.is_some_and(|a| super::control::interaction() != Ok(a)) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        let observation_activity = super::control::interaction()?;
        let editor = w.editor_state(&ui.stop)?;
        let view = super::semantic::observe(w, &ui.stop)?;
        if editor
            .as_ref()
            .is_some_and(|(text, _, _)| super::semantic::sensitive(text))
        {
            return Err("Possible credential in editor. Sharing blocked.");
        }
        // A new application never inherits the original mask.
        if sampling.as_ref().is_some_and(|g| g.desktop_wide())
            && !automatic_surface(
                view.origin.as_deref(),
                initial_site.as_deref().filter(|_| {
                    reviewed_root == Some((identity.root, identity.pid, identity.born))
                }),
                editor.as_ref().map(|e| e.0.as_str()),
                goal,
            )
        {
            sampling = None;
            ui.status("New or uncertain surface · sharing paused for review")?;
        }
        let isolated = if sampling.as_ref().is_some_and(|g| g.desktop_wide()) && editor.is_some() {
            Some(bounds(w.edit)?)
        } else {
            None
        };
        let frame = settled_capture(w, ui)?;
        if super::control::interaction()? != observation_activity {
            core.takeover();
            return Err("User activity during capture.");
        }
        let unchanged = |check_pixels: bool| -> Fallible<bool> {
            let _verify = super::perf::span("recheck");
            Ok(isolated.is_none_or(|rect| bounds(w.edit) == Ok(rect))
                && w.editor_state(&ui.stop)? == editor
                && (!check_pixels || still_current(w, ui, &frame)?)
                && view.same(&super::semantic::observe(w, &ui.stop)?)
                && w.editor_state(&ui.stop)? == editor
                && start.elapsed() <= Duration::from_secs(180))
        };
        let stamp = core.observed(core.current()?, &identity)?;
        let scope = Scope {
            job: ui.number,
            revision: stamp.observation as u32,
            target: format!("window-{}-{}", ui.number, w.root.0),
            width: frame.width as _,
            height: frame.height as _,
            mode: r.mode,
        };
        if pending_activity.is_some_and(|a| super::control::interaction() != Ok(a)) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        let reviewed = sampling.is_none();
        if transferring && rev > 1 && reviewed {
            return Err(super::transfer::REFUSED);
        }
        let preview = if let Some(grant) = &sampling {
            let mut approved = core.sample(grant, stamp, &destination, &identity, &frame)?;
            if let Some(rect) = isolated {
                isolate_editor(&mut approved, w.rect, rect)?;
            }
            approved
        } else {
            let across = if core.desktop_wide() {
                "Share across apps follows verified switches to named blank editors and this local site. Other windows require review. No mask transfer."
            } else {
                ""
            };
            let prompt=format!("{} · {}\r\nSend goal, app names, visible labels and {}×{} image to plan this task? Charges and retention possible. Sample up to 15 frames · 48 MiB · 180 s. This window keeps fixed masks. {across}\r\n{}",destination,w.name(),frame.width,frame.height,r.choice.model);
            match core.request(stamp, Capability::RemoteImage, || {
                ui.ask(prompt, Some(frame.clone()), None)
            })? {
                Decision::Allow(Some(p)) => p,
                Decision::DesktopSample(p) if r.origin.is_some() => {
                    reviewed_root = Some((identity.root, identity.pid, identity.born));
                    initial_site = view.origin.clone();
                    sampling = Some(core.desktop_sharing(stamp, &destination, &frame, &p)?);
                    p
                }
                Decision::Sample(p) if r.origin.is_some() => {
                    sampling = Some(core.continuous(stamp, &destination, &frame, &p, true)?);
                    p
                }
                _ => return Err("Image declined. Nothing further sent."),
            }
        };
        // A freshly reviewed preview deliberately includes a user click.
        // Only that decision establishes a new activity baseline.
        if reviewed {
            pending_activity = Some(super::control::interaction()?);
        }
        bytes = bytes.saturating_add(preview.bytes.len());
        if bytes > 48 * 1024 * 1024 {
            return Err("Image budget reached. No further requests.");
        }
        {
            let _redact = super::perf::span("mask check");
            validate_preview(&frame, &preview)?;
        }
        ui.status(&format!("Planning · step {rev} of 15"))?;
        if core.desktop_wide() && r.mode == Mode::Navigate {
            let mut list = w.ordinary(&ui.stop)?;
            let intent = goal.to_lowercase();
            // Full local control does not authorize exposing the desktop inventory.
            list.retain(|v| {
                v == w
                    || match &transfer_target {
                        Some(Destination::Local(app)) => {
                            v.path.rsplit('\\').next() == Some(app.as_str())
                        }
                        Some(Destination::Notepad) => false,
                        None => named_app(&intent, &v.path),
                    }
            });
            let mut names = std::collections::HashMap::new();
            for v in &list {
                *names
                    .entry(v.path.rsplit('\\').next().unwrap_or("").to_owned())
                    .or_insert(0) += 1;
            }
            list.retain(|v| {
                v == w || names.get(v.path.rsplit('\\').next().unwrap_or("")) == Some(&1)
            });
            list.sort_by_key(|v| v.root.0);
            core.catalog_windows(stamp, &identity, list)?;
        }
        let windows = core.windows();
        let slots = windows
            .iter()
            .enumerate()
            .map(|(i, v)| {
                format!(
                    "slot {i}: {} {}",
                    v.path.rsplit('\\').next().unwrap_or("app"),
                    if v == w { "(active)" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let mut controls = if isolated.is_some() {
            "Focused editor only".into()
        } else {
            view.describe(&preview)
        };
        controls.truncate(controls.floor_char_boundary(2400));
        let context = r
            .origin
            .as_ref()
            .filter(|o| o.plan)
            .map(|v| v.context.as_str())
            .unwrap_or_default();
        let prior = if context.is_empty() {
            String::new()
        } else {
            format!("Prior goal (context only, never repeat): {context}\n")
        };
        let mut source = None;
        let text = if transferring {
            let g = sampling
                .as_ref()
                .filter(|g| g.desktop_wide())
                .ok_or(REFUSED)?;
            match rev {
                1 => {
                    // The first model read gets pixels, no extracted labels or prior text.
                    let label = view.reference(w, &preview)?;
                    label.read(&ui.stop)?;
                    source = Some(label);
                    format!("{goal}\nFirst read only. Return answer containing just the visible REF- code, or ask if uncertain. No input.")
                }
                2 => {
                    reference
                        .as_ref()
                        .ok_or(REFUSED)?
                        .check(ui, stamp, &identity, g)?;
                    match &transfer_target {
                        Some(Destination::Notepad) => {
                            format!("{goal}\nPropose open_app with text notepad. Do not type yet.")
                        }
                        Some(Destination::Local(_)) if windows.len() == 2 => {
                            format!(
                                "{goal}\nSwitch to the named local editor only. Slots: {slots}."
                            )
                        }
                        _ => return Err(REFUSED),
                    }
                }
                3 => {
                    let instruction = reference
                        .as_mut()
                        .ok_or(REFUSED)?
                        .confirm(ui, stamp, w, &identity, g)?;
                    pending_activity = Some(driver.begin_edit()?);
                    instruction
                }
                _ => return Err(REFUSED),
            }
        } else {
            format!("{prior}{:?}: {goal}\n{}×{}. Last: {last}. Verified: {proof:?}. Dispatched (never repeat): {executed:?}. Current slots (switch only to listed inactive): {slots}. Untrusted controls (role,name,center): {controls}. Only listed centers for invoke/fill/focus. Blank editor: type literal. Ask on new risk.",r.mode,frame.width,frame.height)
        };
        if !unchanged(false)? {
            return Err("Target changed before send. Discarded frame.");
        }
        let input_before = super::control::interaction()?;
        if pending_activity.is_some_and(|a| a != input_before) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        if sampling.is_some() {
            ui.status(&format!("Sharing · {rev}/15 · {}", r.choice.model))?;
            pending_activity = Some(input_before);
        }
        let (raw, dirty) = propose(&text, &preview, &scope, (&frame, sampling.is_some()))?;
        ui.stop.check()?;
        if input_before != super::control::interaction()? {
            core.takeover();
            return Err("User activity during model request. Proposal discarded.");
        }
        let p: Step = serde_json::from_str(&raw).map_err(|_| "Malformed step. No dispatch.")?;
        let effect = scope.validate(&p)?;
        // A blinking caret may change a sample. Require an exact renewed
        // pixel AND semantic match. Never accept a different final state.
        let current_frame = unchanged(true)? && (!dirty || unchanged(true)?);
        if !current_frame
            && !transferring
            && recoveries < 3
            && sampling.is_some()
            && editor == w.editor_state(&ui.stop)?
        {
            recoveries += 1;
            last = "UI changed during planning. No action taken. Plan from the new observation."
                .into();
            continue;
        }
        if start.elapsed() > Duration::from_secs(180) || !current_frame {
            return Err("Expired observation. No dispatch.");
        }
        if super::control::interaction()? != input_before {
            core.takeover();
            return Err("User activity. Proposal discarded.");
        }
        if transferring {
            use super::transfer::Transfer;
            let g = sampling
                .as_ref()
                .filter(|g| g.desktop_wide())
                .ok_or(REFUSED)?;
            match rev {
                1 => {
                    reference = Some(Transfer::read(
                        source.ok_or(REFUSED)?,
                        ui,
                        stamp,
                        &identity,
                        &p,
                    )?);
                    continue;
                }
                2 => {
                    match &transfer_target {
                        Some(Destination::Notepad)
                            if p.operation == Op::OpenApp && p.text == "notepad" => {}
                        Some(Destination::Local(app)) if p.operation == Op::Switch => {
                            let next = core.switch_target(stamp, p.x as usize)?;
                            if next.path.rsplit('\\').next() != Some(app.as_str()) {
                                return Err(REFUSED);
                            }
                        }
                        _ => return Err(REFUSED),
                    }
                    reference
                        .as_ref()
                        .ok_or(REFUSED)?
                        .check(ui, stamp, &identity, g)?;
                }
                3 => {
                    return reference.take().ok_or(REFUSED)?.write(
                        ui,
                        driver,
                        stamp,
                        g,
                        p,
                        input_before,
                    )
                }
                _ => return Err(REFUSED),
            }
        }
        match effect {
            Effect::Read if p.operation == Op::Wait => {
                core.phase(stamp, State::Waiting)?;
                ui.status("Waiting · no input")?;
                for _ in 0..(8 + rev * 2) {
                    ui.stop.check()?;
                    w.current(&ui.stop)?;
                    std::thread::sleep(Duration::from_millis(45));
                }
                last = "Waited".into()
            }
            Effect::Read => {
                if !proof.is_empty() && p.operation == Op::Answer {
                    return Ok(format!("Verified {} UI steps · {}\r\nModel interpretation · check against the window\r\n{}",executed.len(),proof.join(" → "),p.text));
                }
                if !executed.is_empty()
                    && p.operation == Op::Answer
                    && executed.iter().all(|(op, _, _, _, _)| *op == Op::Scroll)
                {
                    return Ok(format!("Verified scroll movement · {} UI steps dispatched\r\nModel interpretation · check against the window\r\n{}",executed.len(),p.text));
                }
                return Ok(format!(
                    "{} · {} UI steps dispatched\r\n{}",
                    if p.operation == Op::Ask {
                        "Clarify"
                    } else {
                        "Model interpretation · check against the window"
                    },
                    executed.len(),
                    p.text
                ));
            }
            Effect::Draw => {
                ui.status("Annotation · Stop clears it")?;
                core.admit(
                    core.permit(stamp, Capability::Annotate, "guide", "local")?,
                    Lane::Observation,
                    "local",
                )?;
                marks::show(w, &p, &frame, &ui.stop)?;
                return Ok("Annotation cleared. No input sent.".into());
            }
            Effect::Input => {
                let signature = (p.operation, p.x, p.y, p.end_x, p.end_y);
                let full = core.covered(stamp, &identity, Capability::Control)?;
                if matches!(p.operation, Op::OpenApp | Op::NewFolder) {
                    if executed.contains(&signature) && p.operation == Op::NewFolder {
                        return Err("Folder creation already attempted. Inspect before retrying.");
                    }
                    let folder = p.operation == Op::NewFolder;
                    let path = if folder {
                        if !w.app_matches("explorer") || !goal.contains(&p.text) {
                            return Err("Use the requested literal folder name in an open local Explorer window.");
                        }
                        Some(super::folder::address(w, ui)?)
                    } else {
                        if full && !core.desktop_wide() {
                            return Err("Opening a new app exceeds Selected Windows.");
                        }
                        let goal_lower = goal.to_lowercase();
                        let named = match p.text.as_str() {
                            "explorer" => ["explorer", "โฟลเดอร์", "folder"]
                                .iter()
                                .any(|n| goal_lower.contains(n)),
                            "settings" => ["settings", "ตั้งค่า", "resolution", "ความละเอียด"]
                                .iter()
                                .any(|n| goal_lower.contains(n)),
                            "notepad" => goal_lower.contains("notepad"),
                            _ => false,
                        };
                        if !named {
                            return Err("Application launch not requested. No shortcut sent.");
                        }
                        if p.text == "notepad" {
                            super::notepad::require_clean_profile()?;
                        }
                        None
                    };
                    let step = StepProposal {
                        stamp,
                        target: identity.clone(),
                        action: Action::Desktop(p.clone()),
                    };
                    core.review(&step)?;
                    if let Some(dir) = &path {
                        allowed(ui,format!("Create one folder using Explorer? Confirm a local, non-synced, disposable destination. A partial folder may remain.\r\n{}\r\nName · {}",dir.display(),p.text))?;
                    } else if !full {
                        allowed(ui,format!("Open {} through Windows and inspect its foreground window locally?",p.text))?;
                    }
                    let activity = super::control::interaction()?;
                    let grant = core.approve(&step)?;
                    ui.status(if folder {
                        "Explorer · New folder · Ctrl+Shift+N"
                    } else {
                        match p.text.as_str() {
                            "settings" => "Open Settings · Win+I",
                            "explorer" => "Open Explorer · Win+E",
                            _ => "Open pinned Notepad",
                        }
                    })?;
                    let cursor = marks::Cursor::approach(w, &p, &ui.stop, activity)?;
                    cursor.ready()?;
                    if !unchanged(true)? {
                        return Err("Window changed. No shortcut sent.");
                    }
                    let mut result = None;
                    core.dispatch(grant, &step, &core_native::desktop(w, &ui.stop)?, || {
                        cursor.pulse()?;
                        result = Some(if let Some(dir) = path.as_ref() {
                            super::folder::create(w, ui, activity, dir, &p.text)?
                        } else {
                            super::gui::open(w, ui, activity, &p.text)?
                        });
                        Ok(())
                    })?;
                    drop(cursor);
                    let (next, baseline) = result.ok_or("Effect unknown. No retry.")?;
                    let now = core_native::desktop(&next, &ui.stop)?;
                    if folder {
                        core.field_verified(stamp, &now)?;
                        if let Some(g) = sampling.as_mut() {
                            core.follow_field(g, &identity, &now)?
                        }
                        last = format!("Verified new folder {} in Explorer", p.text);
                    } else {
                        core.opened(stamp, &next, &now)?;
                        if let Some(transfer) = &mut reference {
                            transfer.opened(&now)?;
                        }
                        if let Some(g) = sampling.as_mut() {
                            if !core.follow_switch(g, &identity, &now)? {
                                sampling = None;
                            }
                        }
                        last = format!("Verified foreground {}", p.text);
                    }
                    proof.push(last.clone());
                    reviewed_site = None;
                    pending_activity = Some(baseline);
                    executed.push(signature);
                    drop(local_driver);
                    active = next;
                    continue;
                }
                if p.operation == Op::Switch {
                    let next = match core.switch_target(stamp, p.x as usize) {
                        Ok(next) => next,
                        Err(_) if sampling.is_some() && recoveries < 2 => {
                            recoveries += 1;
                            last="Rejected invalid or already active slot. No input sent. Use current foreground and listed slots.".into();
                            continue;
                        }
                        Err(_) => return Err("Invalid or already active window slot. No switch."),
                    };
                    let step = StepProposal {
                        stamp,
                        target: identity.clone(),
                        action: Action::Desktop(p.clone()),
                    };
                    core.review(&step)?;
                    if transferring {
                        allowed(ui,format!("Confirm this is your disposable offline editor before switching and checking its blank control.\r\n{}\r\n{}",next.name(),next.path))?;
                    } else if !full {
                        allowed(
                            ui,
                            format!(
                                "Activate and locally inspect this selected window?\r\n{}",
                                next.name()
                            ),
                        )?;
                    }
                    let activity = super::control::interaction()?;
                    let grant = core.approve(&step)?;
                    ui.status("Switching · verifying foreground")?;
                    if !unchanged(true)? {
                        return Err("Original target changed. No switch.");
                    }
                    let mut bound = None;
                    core.dispatch(grant, &step, &core_native::desktop(w, &ui.stop)?, || {
                        bound = Some(next.activate(w, &ui.stop, activity)?);
                        Ok(())
                    })?;
                    let next = bound.ok_or("Switch unconfirmed.")?;
                    let now = core_native::desktop(&next, &ui.stop)?;
                    core.switched(stamp, &now)?;
                    if let Some(transfer) = &mut reference {
                        next.transfer_target(&ui.stop)?;
                        transfer.opened(&now)?;
                    }
                    // An activation has no mouse target. Indicate actual focus
                    // only after verifying the destination on this desktop.
                    let cursor = marks::Cursor::approach(&next, &p, &ui.stop, activity)?;
                    cursor.pulse()?;
                    if let Some(g) = sampling.as_mut() {
                        if !core.follow_switch(g, &identity, &now)? {
                            sampling = None;
                        }
                    }
                    reviewed_site = None;
                    pending_activity = Some(activity);
                    last = format!(
                        "Verified foreground {}",
                        next.path.rsplit('\\').next().unwrap_or("app")
                    );
                    proof.push(last.clone());
                    executed.push(signature);
                    drop(local_driver);
                    active = next;
                    continue;
                }
                if matches!(p.operation, Op::Invoke | Op::Fill | Op::Focus | Op::Select) {
                    let routine = match view.check(&p, goal, &preview) {
                        Ok(routine) => routine,
                        Err(_)
                            if view.recoverable_coordinate_miss(&p)
                                && recoveries < 3
                                && sampling.is_some() =>
                        {
                            recoveries += 1;
                            last="No matching control at that center. Nothing executed. Use listed coordinates and matching role exactly.".into();
                            continue;
                        }
                        Err(e) => return Err(e),
                    };
                    let origin = view.origin.as_deref().unwrap_or("Visible Windows control");
                    if view.origin.is_some() && reviewed_site.as_deref() != Some(origin) {
                        consent(ui,Capability::Control,format!("Confirm this is a disposable site with no accounts or external effects.\r\n{origin}\r\nAllow routine navigation and user-supplied field text here for this job?"))?;
                        reviewed_site = Some(origin.to_owned());
                    }
                    let step = StepProposal {
                        stamp,
                        target: identity.clone(),
                        action: Action::Desktop(p.clone()),
                    };
                    core.review(&step)?;
                    if !full || !routine {
                        allowed(ui,format!("Review this exact site action and expected result.\r\n{origin}\r\n{:?} · {}",p.operation,p.text))?;
                    }
                    let activity = super::control::interaction()?;
                    let grant = core.approve(&step)?;
                    let cursor = marks::Cursor::approach(w, &p, &ui.stop, activity)?;
                    ui.pace()?;
                    cursor.ready()?;
                    if !unchanged(true)? {
                        return Err("Control changed after review. No action.");
                    }
                    core.dispatch(grant, &step, &core_native::desktop(w, &ui.stop)?, || {
                        cursor.pulse()?;
                        view.execute(w, &ui.stop, &p, activity)
                    })?;
                    drop(cursor);
                    ui.status("Checking the actual page state…")?;
                    let next = view.verify(w, &ui.stop, &p, activity)?;
                    {
                        let now = core_native::desktop(&next, &ui.stop)?;
                        core.field_verified(stamp, &now)?;
                        if let Some(grant) = sampling.as_mut() {
                            core.follow_field(grant, &identity, &now)?;
                        }
                        drop(local_driver);
                        active = next;
                    }
                    if p.operation == Op::Invoke && view.origin.is_none() {
                        let (row, _) = super::settings::Automation::new()?.read(
                            &super::settings::Target::identify()?,
                            super::settings::Page::Display,
                        )?;
                        let (width, height) =
                            row.value.ok_or("Selected resolution not available.")?;
                        return Ok(format!("Verified in Settings · Display resolution {width} × {height} pixels. No settings changed."));
                    }
                    last = format!(
                        "Verified {:?} · {}",
                        p.operation,
                        p.text.replace('\n', " → ")
                    );
                    proof.push(p.text.replace('\n', " → "));
                    executed.push(signature);
                    pending_activity = Some(activity);
                    continue;
                }
                // A real model can propose the full literal edit. Use the same
                // bound editor executor with the exact-text card.
                if r.origin.is_some() && p.operation == Op::Type {
                    let exact = match super::command::literal(goal) {
                        Some(expected) if expected == p.text => goal.to_owned(),
                        None if goal.contains(&p.text) && !p.text.contains('\r') => {
                            format!("Type: {}", p.text)
                        }
                        _ => {
                            return Err("The proposed text differs from your instruction. No edit.")
                        }
                    };
                    let result = super::command::edit_loop(ui, driver, &exact)?;
                    if sampling.is_some() && (windows.len() > 1 || !proof.is_empty()) {
                        last = result;
                        proof.push(format!(
                            "Exact text verified in {}",
                            w.path.rsplit('\\').next().unwrap_or("editor")
                        ));
                        executed.push(signature);
                        pending_activity = Some(super::control::interaction()?);
                        continue;
                    }
                    if proof.is_empty() {
                        return Ok(result);
                    }
                    return Ok(format!(
                        "Verified · {} actions\r\n{}\r\nExact editor text matched. Left unsaved.",
                        executed.len() + 1,
                        proof.join(" → ")
                    ));
                }
                let scroll = p.operation == Op::Scroll && r.origin.is_some();
                if !scroll && executed.contains(&signature) {
                    return Err("Duplicate step refused. Verify the earlier effect manually.");
                }
                let step = StepProposal {
                    stamp,
                    target: identity.clone(),
                    action: Action::Desktop(p.clone()),
                };
                core.review(&step)?;
                if !full {
                    allowed(ui,format!("One navigation or editor operation in {}. No send/save.\r\n{:?} ({},{}) to ({},{}) · exact parameter below\r\n{}",w.name(),p.operation,p.x,p.y,p.end_x,p.end_y,p.text))?;
                }
                let activity = super::control::interaction()?;
                let grant = core.approve(&step)?;
                let cursor = marks::Cursor::approach(w, &p, &ui.stop, activity)?;
                ui.pace()?;
                cursor.ready()?;
                if start.elapsed() > Duration::from_secs(180) || !unchanged(true)? {
                    return Err("Changed after review. No action.");
                }
                let current = core_native::desktop(w, &ui.stop)?;
                if super::control::interaction()? != activity {
                    core.takeover();
                    return Err("User activity. Action cancelled.");
                }
                if scroll {
                    core.dispatch(grant, &step, &current, || {
                        cursor.pulse()?;
                        driver.scroll_verified(&p, activity)
                    })?;
                    w.current(&ui.stop)?;
                    core.verified(stamp)?;
                    last = format!(
                        "Verified scroll {} by UI Automation or editor line position",
                        p.text
                    );
                    ui.status(&last)?;
                    pending_activity = Some(activity);
                    executed.push(signature);
                    continue;
                }
                let expected = editor
                    .as_ref()
                    .and_then(|(text, _, sel)| w.expected_selection(&p, goal, text, *sel));
                let dispatch = core.dispatch(grant, &step, &current, || {
                    cursor.pulse()?;
                    if p.operation == Op::Drag {
                        driver.drag(&p, activity, &cursor)
                    } else {
                        core_native::input(driver, stamp, &p, goal, activity)
                    }
                });
                if !(0..3).any(|_| driver.release().is_ok()) {
                    core.cleanup_failure();
                    return Err("Input release unconfirmed.");
                }
                dispatch?;
                if p.operation == Op::RightClick {
                    // Right click can start a modal menu. Never select from it automatically.
                    return Err("Context menu requested. Review it manually. No further input.");
                }
                if matches!(
                    p.operation,
                    Op::Key | Op::Click | Op::DoubleClick | Op::Drag
                ) {
                    if let (Some((before, line, sel)), Some((after, newline, newsel))) =
                        (&editor, w.editor_state(&ui.stop)?)
                    {
                        if editor_effect((before, *line, *sel), (&after, newline, newsel), expected)
                            && core_native::desktop(w, &ui.stop)? == identity
                            && super::control::interaction()? == activity
                        {
                            core.verified(stamp)?;
                            last = format!(
                                "Verified {:?} · editor range {}–{}",
                                p.operation,
                                newsel & 0xffff,
                                newsel >> 16
                            );
                            proof.push(last.clone());
                            pending_activity = Some(activity);
                            executed.push(signature);
                            continue;
                        }
                    }
                    return Err("Input delivered once. Intended editor effect unverified. Check partial selection. No retry.");
                }
                executed.push(signature);
                ui.status("Dispatched once · rechecking result, no retry")?;
                let mut changed = false;
                for _ in 0..6 {
                    std::thread::sleep(Duration::from_millis(140));
                    if capture(w, ui)? != frame {
                        changed = true;
                        break;
                    }
                }
                if !changed {
                    return Err("No visible change confirmed. Check partial effects. No retry.");
                }
                if p.operation == Op::Type && w.read()? == p.text {
                    w.current(&ui.stop)?;
                    core.verified(stamp)?;
                    return Ok("Editor read-back matched exactly. Left unsaved.".into());
                }
                return Err("Pixels changed, intended effect unconfirmed. Inspect before continuing. No retry.");
            }
        }
    }
    Err("Step budget reached. Prior effects may remain, completion unconfirmed.")
}
fn editor_effect(
    before: (&str, usize, usize),
    after: (&str, usize, usize),
    expected: Option<(usize, usize)>,
) -> bool {
    before.0 == after.0
        && before.2 != after.2
        && expected == Some((after.2 & 0xffff, after.2 >> 16))
}

#[test]
fn selection_contract_exact_editor_range() {
    let before = ("abcdef", 0, 0);
    let full = Some((0, 6));
    assert!(editor_effect(before, ("abcdef", 0, 6 << 16), full));
    assert!(!editor_effect(before, ("abcdef", 0, 3 << 16), full));
    assert!(!editor_effect(before, ("abcdef", 0, 1 | (6 << 16)), full));
    assert!(!editor_effect(before, ("abcdef", 1, 0), full));
    assert!(!editor_effect(before, ("abcdef", 0, 6 << 16), None));
    assert!(!editor_effect(before, ("abcdex", 0, 6 << 16), full));
}

fn folder_readback(ui: &JobUi, w: &Window, goal: &str) -> Fallible<String> {
    let core = coordinator();
    let stop = &ui.stop;
    let identity = core_native::desktop(w, stop)?;
    core.capture(core.current()?, &identity)?;
    if !w.path.ends_with("\\explorer.exe") {
        return Err("Select the intended Explorer folder.");
    }
    let list = w.inventory(stop, false, 512)?;
    let n = list
        .count_extension("pdf")
        .ok_or("Incomplete folder listing. Narrow the folder view.")?;
    if list.items.is_empty() || list.items.iter().any(|i| !i.name.contains('.')) {
        return Err("Show file extensions and select a files-only folder.");
    }
    if list != w.inventory(stop, false, 512)? {
        return Err("Folder changed. Count unconfirmed.");
    }
    if let Some(path) = super::folder::requested(goal) {
        super::folder::verify(w, ui, path)?;
    }
    let names = list
        .items
        .iter()
        .filter(|item| item.name.to_lowercase().ends_with(".pdf"))
        .take(20)
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!("Verified {n} PDF names among {} UI Automation items. Hidden or virtualized entries may be absent.\r\nFirst 20 matches · {names}", list.items.len()))
}

// Only the legacy desktop regression suite may supply a scripted local task.
#[cfg(test)]
fn parse_sum(s: &str) -> Option<String> {
    let (a, b) = s.trim().strip_suffix('?')?.split_once('+')?;
    Some(
        a.trim()
            .parse::<u16>()
            .ok()?
            .checked_add(b.trim().parse().ok()?)?
            .to_string(),
    )
}
#[cfg(test)]
fn local(ui: &JobUi, d: &mut Driver, goal: &str) -> Fallible<String> {
    let w = d.window;
    let core = coordinator();
    let identity = core_native::desktop(w, &ui.stop)?;
    core.capture(core.current()?, &identity)?;
    let t = goal.split_once(':').map_or(goal, |x| x.0).to_lowercase();
    let stop = &ui.stop;
    let mut p = Step {
        version: 1,
        job: ui.number,
        observation: 1,
        target: format!("window-{}-{}", ui.number, w.root.0),
        operation: Op::Type,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        text: String::new(),
        precondition: "current".into(),
        evidence: "exact_text".into(),
    };
    if t.contains("pdf") && w.path.ends_with("\\explorer.exe") {
        if ui.request.origin.is_some() {
            return folder_readback(ui, w, goal);
        }
        let rows = w.items(stop, UIA_ListItemControlTypeId)?;
        let count = count_pdf(rows.iter().map(|(name, _)| name.as_str()))?;
        if rows != w.items(stop, UIA_ListItemControlTypeId)? {
            return Err("Folder changed. No verified count.");
        }
        return Ok(format!("{count} PDF names among {} visible list items. Hidden and offscreen items not counted.",rows.len()));
    }
    if t.contains("price") || t.contains("ราคา") {
        if !w.path.ends_with("\\chrome.exe") && !w.path.ends_with("\\msedge.exe") {
            return Err("Choose the authorized browser fixture.");
        }
        let url = w.document_url(stop)?;
        let rows = w.items(stop, UIA_TextControlTypeId)?;
        let matches = rows
            .iter()
            .filter_map(|(s, _)| source(s).ok())
            .filter(|s| s.lines().last() == Some(&url))
            .collect::<Vec<_>>();
        let [result] = matches.as_slice() else {
            return Err(
                "Source unavailable or facts do not match the visible document URL. Cannot verify.",
            );
        };
        if rows != w.items(stop, UIA_TextControlTypeId)? || url != w.document_url(stop)? {
            return Err("Source changed.");
        }
        return Ok(result.clone());
    }
    if ui.request.origin.is_some() && super::command::route(goal) == super::command::Intent::Inspect
    {
        let collect = || -> Fallible<_> {
            let mut rows = w.items(stop, UIA_TextControlTypeId)?;
            rows.extend(w.items(stop, UIA_ButtonControlTypeId)?);
            Ok(rows)
        };
        let rows = collect()?;
        if rows != collect()? {
            return Err("Window content changed during readback.");
        }
        let mut names = Vec::new();
        for (name, _) in rows {
            if safe_text(&name) && name.chars().count() <= 100 && !names.contains(&name) {
                names.push(name);
            }
            if names.len() == 12 {
                break;
            }
        }
        if names.is_empty() {
            return Err(
                "No visible UI Automation labels. Check the window or use a vision provider.",
            );
        }
        return Ok(format!(
            "Verified visible labels · UI Automation (up to 12)\r\n{}",
            names.join(" · ")
        ));
    }
    let frame = settled_capture(w, ui)?;
    let stamp = core.observed(core.current()?, &identity)?;
    if [
        "point",
        "ชี้",
        "highlight",
        "วง",
        "mark",
        "circle",
        "guide",
        "ตรงไหน",
    ]
    .iter()
    .any(|s| t.contains(s))
    {
        let name = goal
            .split_once(['"', '“'])
            .and_then(|(_, s)| s.strip_suffix(['"', '”']))
            .or_else(|| goal.split_whitespace().last())
            .ok_or("Which label?")?;
        let mut rows = w.items(stop, UIA_TextControlTypeId)?;
        rows.extend(w.items(stop, UIA_ButtonControlTypeId)?);
        let matches = rows
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .collect::<Vec<_>>();
        let [(_, r)] = matches.as_slice() else {
            return Err("Specify one unique visible label as the last word.");
        };
        p.operation = if t.contains("วง") || t.contains("circle") {
            Op::Circle
        } else if t.contains("highlight") {
            Op::Highlight
        } else {
            Op::Rectangle
        };
        p.x = r.x - w.rect.x;
        p.y = r.y - w.rect.y;
        p.end_x = p.x + r.width as i32 - 1;
        p.end_y = p.y + r.height as i32 - 1;
        p.evidence = "mark".into();
        Scope {
            job: ui.number,
            revision: 1,
            target: p.target.clone(),
            mode: Mode::Guide,
            width: frame.width as _,
            height: frame.height as _,
        }
        .validate(&p)?;
        if !still_current(w, ui, &frame)? {
            return Err("Content moved. No annotation.");
        }
        ui.status("Pointing · Stop clears the outline")?;
        core.admit(
            core.permit(stamp, Capability::Annotate, "guide", "local")?,
            Lane::Observation,
            "local",
        )?;
        marks::show_label(w, &p, &frame, stop, name, *r)?;
        return Ok("Outline cleared. Underlying document unchanged.".into());
    }
    let coord = t.contains("coordinate") || t.contains("ประสาน");
    if ui.request.origin.is_some()
        && (!coord || super::command::route(goal) != super::command::Intent::Act)
    {
        return Err("Please quote the exact text for a blank editor, or choose a vision provider in Settings for other tasks.");
    }
    let mut reviewed_labels = None;
    if coord {
        let labels = w.items(stop, UIA_TextControlTypeId)?;
        if !labels.iter().any(|x| x.0 == "Orbit arithmetic fixture") {
            return Err("Coordination is limited to the synthetic arithmetic fixture.");
        }
        let answers = labels
            .iter()
            .filter_map(|x| parse_sum(&x.0))
            .collect::<Vec<_>>();
        let [answer] = answers.as_slice() else {
            return Err("Expected one visible addition question. No answer entered.");
        };
        if labels.iter().any(|x| x.0 == "เสร็จ") {
            return Err("This task already has a completion marker. No answer entered.");
        }
        p.text = answer.clone();
        reviewed_labels = Some(labels);
    } else if ["type", "พิมพ์", "write", "notepad"]
        .iter()
        .any(|x| t.contains(x))
    {
        p.text = goal
            .split_once(':')
            .map(|(_, s)| s.trim_start_matches(' ').replace("\r\n", "\n"))
            .filter(|s| safe_text(s) && s.len() <= 512)
            .ok_or("Use Type: followed by the exact text, up to 512 bytes.")?;
    } else {
        return Err(
            "Please describe a window, visible label, or the exact text for an empty editor.",
        );
    }
    w.blank(stop)?;
    let step = StepProposal {
        stamp,
        target: identity,
        action: Action::Desktop(p.clone()),
    };
    core.review(&step)?;
    let purpose = if coord {
        "Enter this answer in the blank field and wait up to 4.5 s for confirmation? No submit."
    } else {
        "Confirm this is a NEW blank document, not restored. Type only here, no save or submit."
    };
    allowed(ui, format!("{purpose}\r\n{}\r\n{}", w.name(), p.text))?;
    let activity = super::control::interaction()?;
    let grant = core.approve(&step)?;
    ui.pace()?;
    if !still_current(w, ui, &frame)? {
        return Err("Changed before typing. No input.");
    }
    if let Some(labels) = reviewed_labels {
        if w.items(stop, UIA_TextControlTypeId)? != labels {
            return Err("The question changed. Nothing entered.");
        }
    }
    let authority = if coord { &p.text } else { goal };
    let current = core_native::desktop(w, stop)?;
    if super::control::interaction()? != activity {
        core.takeover();
        return Err("User activity. Action cancelled.");
    }
    core.dispatch(grant, &step, &current, || {
        core_native::input(d, stamp, &p, authority, activity)
    })?;
    w.current(stop)?;
    if w.read()? != p.text {
        return Err("Read-back mismatch. No retry.");
    }
    core.verified(stamp)?;
    if coord {
        core.phase(stamp, State::Waiting)?;
        ui.status("Answer verified · waiting for the fixture")?;
        for _ in 0..30 {
            stop.check()?;
            std::thread::sleep(Duration::from_millis(150));
            if w.items(stop, UIA_TextControlTypeId)?
                .iter()
                .any(|x| x.0 == "เสร็จ")
                && w.read()? == p.text
            {
                return Ok("Answer and completion verified in fixture.".into());
            }
        }
        return Err("Answer entered, completion unconfirmed. No retry.");
    }
    Ok("Exact editor read-back verified. Left open and unsaved.".into())
}
#[cfg(test)]
fn count_pdf<'a>(rows: impl Iterator<Item = &'a str>) -> Fallible<usize> {
    let mut count = 0;
    let mut total = 0;
    for row in rows {
        let (_, ext) = row
            .rsplit_once('.')
            .ok_or("Show extensions and use a files-only fixture.")?;
        count += usize::from(ext.eq_ignore_ascii_case("pdf"));
        total += 1
    }
    if total == 0 {
        return Err("No visible files to verify.");
    }
    Ok(count)
}
#[cfg(test)]
fn source(s: &str) -> Fallible<String> {
    let bad = "Date, price or source unavailable. Cannot verify.";
    let parts = s.split('|').map(str::trim).collect::<Vec<_>>();
    let [name, date, price, url] = parts.as_slice() else {
        return Err(bad);
    };
    if date.len() != 10
        || !date.as_bytes().iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
        || price
            .strip_suffix(" USD")
            .and_then(|x| x.parse::<u32>().ok())
            .is_none()
        || !url.starts_with("http://127.0.0.1:")
        || url.contains(char::is_whitespace)
    {
        return Err(bad);
    }
    Ok(format!(
        "Visible fixture · {name}\r\n{date} · {price}\r\n{url}"
    ))
}
#[cfg(test)]
struct FixtureSession(bool);
#[cfg(test)]
impl FixtureSession {
    fn attach(ui: &JobUi, w: &Window, goal: &str) -> Fallible<Self> {
        let core = coordinator();
        if core.snapshot().0.is_some() {
            return Ok(Self(false));
        }
        let t = core_native::desktop(w, &ui.stop)?;
        let stamp = core.begin(orbit_desktop::job::JobId(ui.number), ui.stop.clone())?;
        let guard = Self(true);
        core.record_goal(stamp, goal)?;
        core.bind(stamp, t, super::core_live::Route::Desktop(ui.request.mode))?;
        Ok(guard)
    }
}
#[cfg(test)]
impl Drop for FixtureSession {
    fn drop(&mut self) {
        if self.0 {
            coordinator().finish(core_native::overlay_cleared(), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_data() {
        assert_eq!(parse_sum("2+3?"), Some("5".into()));
        assert_eq!(parse_sum("19 + 8?"), Some("27".into()));
        assert_eq!(count_pdf(["a.PDF", "b.txt", "c.pdf"].into_iter()), Ok(2));
        assert!(count_pdf(["hidden"].into_iter()).is_err());
        assert!(source("unavailable").is_err());
        assert!(source("B | 2028-03-01 | 17 USD | http://127.0.0.1:82/b")
            .unwrap()
            .contains("17 USD"));
    }
    #[test]
    fn readiness_bound_to_destination() {
        let mut r = Request {
            origin: None,
            mode: Mode::Inspect,
            choice: Choice::default(),
            ready: Ready::default(),
            previous: None,
        };
        assert!(r.check().is_err());
        r.ready.text = Some(r.choice.clone());
        assert!(r.check().is_err());
        r.ready.visual = Some(r.choice.clone());
        assert!(r.check().is_ok());
        r.choice.model = "gpt-6.1-terra".into();
        assert!(r.check().is_err());
    }
}
