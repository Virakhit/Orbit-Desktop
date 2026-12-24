//! One job, one immutable destination and target. No proposal is queued.
//! All frames, approvals and model outputs expire with the worker.
use super::{
    agent::*,
    control::{Driver, Window},
    core_live::provider as binding,
    core_live::{coordinator, validate_preview, Action, Capability, Lane, State, StepProposal},
    core_native, marks,
    native::*,
    notepad,
    services::*,
    worker::*,
    Fallible,
};

use std::time::{Duration, Instant};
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
pub fn run(ui: &JobUi, goal: &str, r: &Request) -> Fallible<Outcome> {
    let core = coordinator();
    let stamp = core.current()?;
    if stamp.job.0 != ui.number {
        return Err("Wrong active job");
    }
    standard_user()?;
    r.check()?;
    let now = Instant::now();
    let c = &r.choice;
    let key = binding::key(c, stamp);
    let mut usage = Usage::default();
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
            let act = super::command::route(goal) == super::command::Intent::Act;
            let fresh = matches!(r.mode, Mode::Local | Mode::Navigate)
                && notepad::requested(goal)
                && (r.origin.is_none() || act);
            let w = if fresh {
                notepad::launch(ui)?
            } else if let Some(origin) = &r.origin {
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
                if candidate.path.ends_with("\\notepad.exe")
                    && matches!(r.mode, Mode::Local | Mode::Navigate)
                {
                    return Err("Existing Notepad excluded. Request a new blank Notepad in a clean profile.");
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
            consent(ui,Capability::LocalCapture,format!("Job {} · local observation only\r\n{}\r\nRead this window in memory for this task?\r\n{purpose}",ui.number,w.name()))?;
            if core_native::desktop(&w, &ui.stop)? != identity {
                return Err("Target changed during approval.");
            }
            core.bind(stamp, identity, super::core_live::Route::Desktop(r.mode))?;
            w.inspect(&ui.stop)?;
            if fresh {
                w.blank(&ui.stop)?;
            }
            let mut driver = Driver::new(&w, &ui.stop);
            let result = if r.mode == Mode::Local {
                if r.origin.is_some() && !act && super::command::literal(goal).is_some() {
                    Err("Please clarify whether you want an edit. No input sent.")
                } else if r.origin.is_some() && super::command::literal(goal).is_some() {
                    super::command::edit_loop(ui, &mut driver, goal)
                } else {
                    local(ui, &mut driver, goal)
                }
            } else {
                visual(
                    ui,
                    &mut driver,
                    goal,
                    r,
                    |text, image, scope| {
                        let dest = binding::destination(c);
                        let g = core.permit(
                            core.current()?,
                            Capability::RemoteImage,
                            "reviewed command and PNG",
                            &dest,
                        )?;
                        std::thread::scope(|threads| {
                            let activity = super::control::interaction()?;
                            let worker =
                                core.spawn(threads, Lane::Provider, g, &dest, |token| {
                                    let current = core.current()?;
                                    core.gate(current, &binding::key(c, current), r.mode)?;
                                    usage.call(c, token, text, Some(image), Some(scope))
                                })?;
                            // Remain responsive to focus loss and intervention during transport.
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
                                std::thread::sleep(Duration::from_millis(25));
                            }
                            worker.join().map_err(|_| "Provider worker failed")?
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
    let frame = std::thread::scope(|scope| {
        core.spawn(scope, Lane::Observation, g, "local", |token| {
            use windows::Win32::System::Com::*;
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .map_err(|_| "Capture COM unavailable")?;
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
    let mut previous = capture(w, ui)?;
    for _ in 0..4 {
        ui.stop.check()?;
        std::thread::sleep(Duration::from_millis(100));
        let next = capture(w, ui)?;
        if previous == next {
            return Ok(next);
        }
        previous = next;
    }
    Err("The window is still changing. Wait for it to settle.")
}

pub(super) fn visual(
    ui: &JobUi,
    driver: &mut Driver,
    goal: &str,
    r: &Request,
    mut propose: impl FnMut(&str, &orbit_desktop::screen::ScreenFrame, &Scope) -> Fallible<String>,
    start: Instant,
) -> Fallible<String> {
    r.check()?;
    let w = driver.window;
    let core = coordinator();
    // The existing isolated scripted fixture enters this helper directly.
    #[cfg(test)]
    let _fixture = FixtureSession::attach(ui, w)?;
    let identity = core_native::desktop(w, &ui.stop)?;
    let mut last = "No prior step".to_owned();
    let mut executed: Vec<(Op, i32, i32, i32, i32)> = vec![];
    let mut scroll_scope: Option<(i32, i32, String, Instant, u8)> = None;
    let mut sampling = None;
    let mut bytes = 0usize;
    let destination = binding::destination(&r.choice);
    let mut pending_activity = None;
    for rev in 1..=6 {
        if start.elapsed() > Duration::from_secs(180) {
            return Err("Time budget reached. Inspect any partial work.");
        }
        ui.status("Capturing approved window locally…")?;
        if pending_activity.is_some_and(|a| super::control::interaction() != Ok(a)) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        let editor = w.editor_state(&ui.stop)?;
        let frame = settled_capture(w, ui)?;
        let unchanged = || -> Fallible<bool> {
            Ok(w.editor_state(&ui.stop)? == editor
                && still_current(w, ui, &frame)?
                && w.editor_state(&ui.stop)? == editor)
        };
        let stamp = core.observed(core.current()?, &identity)?;
        let scope = Scope {
            job: ui.number,
            revision: rev,
            target: format!("window-{}-{}", ui.number, w.root.0),
            width: frame.width as _,
            height: frame.height as _,
            mode: r.mode,
        };
        if pending_activity.is_some_and(|a| super::control::interaction() != Ok(a)) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        let preview = if let Some(grant) = &sampling {
            core.sample(grant, stamp, &destination, &identity, &frame)?
        } else {
            let prompt=format!("Send command and this {}×{} image once? Sample up to 6 frames with a mask · 48 MiB raw · 180 s. Charges and retention possible. Check for secrets.\r\n{}\r\n{}",frame.width,frame.height,w.name(),destination);
            match core.request(stamp, Capability::RemoteImage, || {
                ui.ask(prompt, Some(frame.clone()), None)
            })? {
                Decision::Allow(Some(p)) => p,
                Decision::Sample(p) if r.origin.is_some() => {
                    sampling = Some(core.continuous(stamp, &destination, &frame, &p, true)?);
                    p
                }
                _ => return Err("Image declined. Nothing further sent."),
            }
        };
        bytes = bytes.saturating_add(preview.bytes.len());
        if bytes > 48 * 1024 * 1024 {
            return Err("Image budget reached. No further requests.");
        }
        validate_preview(&frame, &preview)?;
        if !unchanged()? {
            return Err("Target changed before send. Discarded frame.");
        }
        ui.status("Sending reviewed PNG and command to the selected destination…")?;
        let text=format!("Mode {:?}. Task: {goal}\nImage {} by {}. Last step: {last}. Already dispatched: {executed:?}. Do not repeat.",r.mode,frame.width,frame.height);
        let input_before = super::control::interaction()?;
        if pending_activity.is_some_and(|a| a != input_before) {
            core.takeover();
            return Err("User activity. Sampling stopped.");
        }
        if sampling.is_some() {
            ui.status(&format!("Sharing · {rev}/6 · {}", r.choice.model))?;
            pending_activity = Some(input_before);
        }
        let raw = propose(&text, &preview, &scope)?;
        ui.stop.check()?;
        if input_before != super::control::interaction()? {
            core.takeover();
            return Err("User activity during model request. Proposal discarded.");
        }
        let p: Step = serde_json::from_str(&raw).map_err(|_| "Malformed step. No dispatch.")?;
        let effect = scope.validate(&p)?;
        if start.elapsed() > Duration::from_secs(180) || !unchanged()? {
            return Err("Expired observation. No dispatch.");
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
                // A real model can propose the full literal edit. Use the same
                // bound executor as offline planning, including the exact-text card.
                if r.origin.is_some() && p.operation == Op::Type {
                    if super::command::literal(goal) != Some(p.text.as_str()) {
                        return Err("The proposed text differs from your instruction. No edit.");
                    }
                    return super::command::edit_loop(ui, driver, goal);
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
                let reuse = scroll
                    && scroll_scope.as_ref().is_some_and(|(x, y, d, at, left)| {
                        (*x, *y) == (p.x, p.y)
                            && d == &p.text
                            && at.elapsed() < Duration::from_secs(30)
                            && *left > 0
                    });
                if scroll && !reuse {
                    allowed(ui,format!("Scroll {} at ({}, {}) in this window only?\r\n{}\r\nUp to 3 pages at this point in 30 seconds. Stop cancels.",p.text,p.x,p.y,w.name()))?;
                    scroll_scope = Some((p.x, p.y, p.text.clone(), Instant::now(), 3));
                } else if !reuse {
                    allowed(ui,format!("One navigation or editor operation in {}. No send/save.\r\n{:?} ({},{}) to ({},{}) · exact parameter below\r\n{}",w.name(),p.operation,p.x,p.y,p.end_x,p.end_y,p.text))?;
                }
                let activity = super::control::interaction()?;
                let grant = core.approve(&step)?;
                ui.pace()?;
                if matches!(
                    p.operation,
                    Op::Move | Op::Click | Op::DoubleClick | Op::Drag | Op::Scroll
                ) {
                    marks::preview_action(w, &scope, &p, &frame, &ui.stop)?;
                }
                if start.elapsed() > Duration::from_secs(180) || !unchanged()? {
                    return Err("Changed after review. No action.");
                }
                let current = core_native::desktop(w, &ui.stop)?;
                if super::control::interaction()? != activity {
                    core.takeover();
                    return Err("User activity. Action cancelled.");
                }
                if scroll {
                    let (_, _, _, at, left) =
                        scroll_scope.as_mut().ok_or("Missing scroll approval.")?;
                    if *left == 0 || at.elapsed() >= Duration::from_secs(30) {
                        return Err("Scroll permission expired.");
                    }
                    *left -= 1;
                    core.dispatch(grant, &step, &current, || {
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
                core.dispatch(grant, &step, &current, || {
                    core_native::input(driver, stamp, &p, goal)
                })?;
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
            return Ok(format!("Verified {n} PDF names among {} UI Automation items. Hidden or virtualized entries may be absent.", list.items.len()));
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
        core_native::input(d, stamp, &p, authority)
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
    fn attach(ui: &JobUi, w: &Window) -> Fallible<Self> {
        let core = coordinator();
        if core.snapshot().0.is_some() {
            return Ok(Self(false));
        }
        let t = core_native::desktop(w, &ui.stop)?;
        let stamp = core.begin(orbit_desktop::job::JobId(ui.number), ui.stop.clone())?;
        let guard = Self(true);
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
