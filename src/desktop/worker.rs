use super::{agent::*, session::Request};
use super::{
    core_live::provider as binding,
    core_live::{coordinator, validate_preview, Action, Capability, Lane, StepProposal},
    core_native,
};
use super::{model::*, native::*, settings::*, Fallible};
use orbit_desktop::{
    audio::*, authorization::*, job::*, overlay::OverlayState, provider::*, runtime::*, screen::*,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::*,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::*;

pub const COMMAND: &str = "เปิด Windows Settings ไปที่ Display แล้วบอกความละเอียดหน้าจอปัจจุบัน";

pub enum Message {
    Verified(Mode),
    Status(String),
    Target(String),
    Ask {
        prompt: String,
        preview: Option<ScreenFrame>,
        reply: Sender<Decision>,
    },
}
pub enum Decision {
    Sample(ScreenFrame),
    DesktopSample(ScreenFrame),
    Allow(Option<ScreenFrame>),
    Deny,
}
pub struct JobUi {
    pub orbit: WindowId,
    pub stop: StopToken,
    pub out: Sender<Message>,
    pub number: u64,

    pub request: Request,
}
impl JobUi {
    pub(super) fn pace(&self) -> Fallible<()> {
        let _time = super::perf::span("pacing");
        let delay = super::ui::action_speed().delay_ms();
        if self.request.origin.is_none() {
            self.status(&format!(
                "Rechecking approved action after {delay} ms delay"
            ))?;
        }
        for _ in 0..delay / 10 {
            self.stop.check()?;
            std::thread::sleep(Duration::from_millis(10));
        }
        self.stop.check()
    }
    fn destination(&self) -> Option<&super::services::Choice> {
        (self.request.mode == Mode::Navigate).then_some(&self.request.choice)
    }

    pub fn tell(&self, msg: Message) -> Fallible<()> {
        self.stop.check()?;
        self.out.send(msg).map_err(|_| "UI closed")
    }
    pub fn status(&self, msg: &str) -> Fallible<()> {
        self.tell(Message::Status(msg.to_owned()))
    }
    pub fn ask(
        &self,
        prompt: String,
        preview: Option<ScreenFrame>,
        target: Option<&Target>,
    ) -> Fallible<Decision> {
        let _pause = super::gui::receipt::approval();
        let _wait = super::perf::span("approval");
        let started = Instant::now();
        let (reply, rx) = channel();
        self.tell(Message::Ask {
            prompt,
            preview,
            reply,
        })?;
        loop {
            self.stop.check()?;
            if started.elapsed() >= Duration::from_secs(180) {
                return Err("Approval expired. Review the current target again.");
            }
            if target.is_some_and(|t| ![t.window, self.orbit].contains(&foreground())) {
                return Err("Focus changed while awaiting consent. Run again.");
            }
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(answer) => {
                    self.stop.check()?;
                    if let (Some(t), Decision::Allow(_)) = (target, &answer) {
                        t.after_dialog(self.orbit, &self.stop)?;
                    }
                    return Ok(answer);
                }
                Err(RecvTimeoutError::Timeout) => continue,
                _ => return Err("Dialog closed"),
            }
        }
    }
}

struct Disabled;
impl MicrophoneCapture for Disabled {
    type Error = &'static str;
    fn start(&mut self) -> Fallible<()> {
        Err("Voice disabled")
    }
    fn stop(&mut self) -> Fallible<AudioClip> {
        Err("Voice disabled")
    }
    fn cancel(&mut self) -> Fallible<()> {
        Ok(())
    }
}
impl SpeechTranscriber for Disabled {
    type Error = &'static str;
    fn transcribe(&mut self, _: &AudioClip) -> Fallible<Transcription> {
        Err("Voice disabled")
    }
}
type Engine =
    Runtime<Planner, Capture, Windows, Disabled, Disabled, OverlayState, PermissionLedger, Windows>;

struct Flow<'a> {
    goal: String,
    ui: &'a JobUi,
    rt: Engine,
    job: JobId,
    api: Rc<Automation>,
    slot: Evidence,
}
impl Flow<'_> {
    fn observe(
        &mut self,
        t: &Target,
        local: &ScreenShareConsentRequest,
        page: Page,
    ) -> Fallible<Snapshot> {
        self.ui
            .status("Capturing Settings locally · checking visible control")?;
        let start = Instant::now();
        let mut reason = "No observation";
        let mut previous = None;
        while start.elapsed() < Duration::from_secs(8) {
            self.ui.stop.check()?;
            let core = coordinator();
            core.capture(core.current()?, &core_native::display(t, &self.ui.stop)?)?;
            match self.api.read(t, page) {
                Err(err) => {
                    previous = None;
                    reason = err;
                }
                Ok((row, _)) => {
                    let when = Instant::now();
                    let frame = self.rt.observe(local)?.frame;
                    match crop(&frame, t.rect, row.area) {
                        Err(err) => {
                            previous = None;
                            reason = err;
                        }
                        Ok(image) => {
                            // Windows animates the page during navigation. Require
                            // two independent, identical reads before proposing.
                            if previous
                                .as_ref()
                                .is_some_and(|s: &Snapshot| s.compare(&row, &image).is_ok())
                            {
                                return Ok(Snapshot {
                                    page,
                                    target: t.clone(),
                                    row,
                                    image,
                                    when,
                                });
                            }
                            previous = Some(Snapshot {
                                page,
                                target: t.clone(),
                                row,
                                image,
                                when,
                            });
                            reason = "Waiting for Settings to finish rendering";
                        }
                    }
                }
            }

            self.ui.status(reason)?;
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(reason)
    }

    fn fresh(&mut self, local: &ScreenShareConsentRequest) -> Fallible<()> {
        let slot = self.slot.borrow();
        let s = slot.as_ref().ok_or("Observation missing")?;
        let core = coordinator();
        core.capture(
            core.current()?,
            &core_native::display(&s.target, &self.ui.stop)?,
        )?;
        let (row, _) = self.api.read(&s.target, s.page)?;
        let frame = self.rt.observe(local)?.frame;
        s.target.check()?;
        s.compare(&row, &crop(&frame, s.target.rect, row.area)?)
    }

    fn plan(&mut self, local: &ScreenShareConsentRequest) -> Fallible<ModelReply> {
        let (mut image, region, purpose) = {
            let slot = self.slot.borrow();
            let s = slot.as_ref().ok_or("No current frame")?;
            let display = s.target.layout.primary();
            let bounds = display
                .virtual_rect_to_local(s.row.area)
                .ok_or("Control outside display")?;
            let purpose = match s.page {
                Page::System => "Identify Display navigation",
                Page::Display => "Read selected resolution",
            };
            (
                s.image.clone(),
                CaptureTarget::Region {
                    display: display.id,
                    bounds,
                },
                purpose,
            )
        };
        let scope = ScreenShareConsentRequest {
            job_id: self.job,
            purpose: ScreenSharePurpose(purpose.into()),
            target: region,
            destination: selection(self.ui.destination()),
        };
        if self.ui.destination().is_some() {
            let CaptureTarget::Region { bounds, .. } = region else {
                return Err("Expected a control crop");
            };
            let prompt = format!(
                "Job {} / {purpose} / send once\r\n\
                 Settings ({}, {}) / {} x {} px\r\n\
                 {} / charges may apply\r\n\
                 Check preview. No secret scan. Provider may retain.",
                self.job.0,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                binding::destination(&self.ui.request.choice)
            );
            let core = coordinator();
            let Decision::Allow(Some(preview)) =
                core.request(core.current()?, Capability::RemoteImage, || {
                    self.ui.ask(
                        prompt,
                        Some(image.clone()),
                        self.slot.borrow().as_ref().map(|s| &s.target),
                    )
                })?
            else {
                return Err("Sharing denied. Display check cancelled.");
            };
            validate_preview(&image, &preview)?;
            image = preview;
        }
        self.ui
            .status("Checking the current control against the approved area")?;
        self.fresh(local)?;
        let request = ModelRequest {
            job_id: self.job,
            selection: scope.destination.clone(),
            prompt: self.goal.clone(),
            images: vec![encode(&image)?],
        };
        self.rt.consent(&scope, true)?;
        self.ui.status(if self.ui.destination().is_some() {
            "Sending only the reviewed crop to the selected model"
        } else {
            "Local observation only"
        })?;
        let core = coordinator();
        let stamp = core.current()?;
        let activity = super::control::interaction()?;
        if let Some(destination) = self.ui.destination() {
            core.gate(
                stamp,
                &binding::key(destination, stamp),
                self.ui.request.mode,
            )?;
            let dest = binding::destination(destination);
            let permission = core.permit(stamp, Capability::RemoteImage, purpose, &dest)?;
            core.admit(permission, Lane::Provider, &dest)?;
        }
        let reply = self.rt.propose(&scope, request);
        self.rt.consent(&scope, false)?;
        let reply = reply?;
        if super::control::interaction()? != activity {
            core.takeover();
            return Err("User activity during planning. Proposal discarded.");
        }
        core.token(stamp)?.check()?;
        self.fresh(local)?;
        Ok(reply)
    }

    fn display(&mut self) -> Fallible<String> {
        self.ui.status("Opening Windows Settings · System")?;
        let t = launch(self.ui.orbit, &self.ui.stop)?;
        let core = coordinator();
        let identity = core_native::display(&t, &self.ui.stop)?;
        self.ui.tell(Message::Target(format!(
            "Settings   ·   PID {}   ·   HWND {:X}   ·   primary",
            t.pid, t.window.0
        )))?;
        let local = ScreenShareConsentRequest {
            job_id: self.job,
            purpose: ScreenSharePurpose("Locate Display and verify resolution".into()),
            target: CaptureTarget::Window(t.window),
            destination: ProviderSelection {
                provider: ProviderId("local".into()),
                model: ModelId("capture".into()),
            },
        };
        let network = if self.ui.destination().is_some() {
            "Sharing requires separate approval."
        } else {
            "No network."
        };
        let prompt = format!(
            "Local capture / job {}\r\n{}\r\n\
             Read controls and capture this Settings window in RAM \
             during the job, including rechecks. No files. {network}",
            self.job.0, local.purpose.0
        );
        if !matches!(
            core.request(core.current()?, Capability::LocalCapture, || self.ui.ask(
                prompt,
                None,
                Some(&t)
            ))?,
            Decision::Allow(None)
        ) {
            return Err("Local observation denied. No screenshot taken.");
        }
        if identity != core_native::display(&t, &self.ui.stop)? {
            return Err("Settings changed during approval.");
        }
        core.bind(
            core.current()?,
            identity.clone(),
            super::core_live::Route::Display,
        )?;
        self.rt.consent(&local, true)?;
        for page in [Page::System, Page::Display] {
            let snapshot = self.observe(&t, &local, page)?;
            if page == Page::Display {
                // Two independent, stable UIA reads of the destination page.
                core.verified(core.current()?)?;
            }
            let stamp = core.observed(core.current()?, &identity)?;
            let row = snapshot.row.clone();
            *self.slot.borrow_mut() = Some(snapshot);
            let reply = self.plan(&local)?;
            match page {
                Page::System => {
                    if reply.proposed_actions != [row.click()] || reply.text.is_some() {
                        return Err("Unexpected proposal");
                    }
                    let ActionReviewOutcome::NeedsConfirmation(approval) = self
                        .rt
                        .review_action(self.job, row.click())
                        .map_err(|_| "Display target changed or covered. Run again.")?
                    else {
                        return Err("Untrusted approval state");
                    };
                    let orbit_desktop::input::InputAction::Click { at, .. } = &approval.proposal.0
                    else {
                        return Err("Expected Display navigation");
                    };
                    let step = StepProposal {
                        stamp,
                        target: identity.clone(),
                        action: Action::Display(approval.proposal.0.clone()),
                    };
                    core.review(&step)?;
                    let prompt = format!(
                        "Approve one click / job {} / revision {}\r\n\
                         Settings > System > Display / no setting change\r\n\
                         Left click ({}, {}) / HWND {:X} / monitor {:X}\r\n\
                         Layout {:X} / state {:X}",
                        approval.job_id.0,
                        approval.revision,
                        at.x,
                        at.y,
                        approval.target.window.0,
                        approval.target.display.0,
                        approval.target.topology_revision,
                        approval.target.target_revision
                    );
                    let allow =
                        matches!(self.ui.ask(prompt, None, Some(&t))?, Decision::Allow(None));
                    self.rt.decide(&approval, allow)?;
                    if !allow {
                        return Err("Navigation denied. No click sent.");
                    }
                    self.ui
                        .status("Rechecking focus, target, pixels and approval")?;
                    let activity = super::control::interaction()?;
                    self.ui.pace()?;
                    t.check()?;
                    self.rt
                        .resume_job(self.job)
                        .map_err(|_| "Resume rejected")?;
                    self.fresh(&local)?;
                    let grant = core.approve(&step)?;
                    let current = core_native::display(&t, &self.ui.stop)?;
                    if super::control::interaction()? != activity {
                        core.takeover();
                        return Err("User activity. Navigation cancelled.");
                    }
                    let action = core.dispatch(grant, &step, &current, || {
                        match self.rt.perform_action(self.job, approval.proposal.clone()) {
                            Ok(ActionOutcome::Executed) => Ok(()),
                            _ => Err("Navigation unconfirmed. No retry."),
                        }
                    });
                    self.rt.revoke(&approval)?;
                    action?;
                    self.ui
                        .status("Display invoked · verifying selected value")?;
                }
                Page::Display => {
                    let (w, h) = row.value.ok_or("No selected value")?;
                    if !reply.proposed_actions.is_empty() || reply.text != Some(format!("{w}x{h}"))
                    {
                        return Err("Unverified result");
                    }
                    self.fresh(&local)?;
                    self.rt.consent(&local, false)?;
                    return Ok(format!("Primary monitor (only active display)\r\n{w} × {h} pixels\r\nVerified in Settings > System > Display"));
                }
            }
            self.slot.borrow_mut().take();
        }
        Err("Incomplete task")
    }
}

pub struct Outcome {
    pub text: String,
    pub safe: bool,
}
pub fn work(mut ui: JobUi, mut command: String) -> Outcome {
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return Outcome {
            text: "COM unavailable. No work started.".into(),
            safe: true,
        };
    }
    let core = coordinator();
    let mut stamp = match core.begin(JobId(ui.number), ui.stop.clone()) {
        Ok(s) => s,
        Err(e) => {
            unsafe {
                CoUninitialize();
            }
            return Outcome {
                text: e.into(),
                safe: core.snapshot().0.is_none(),
            };
        }
    };
    let mut corrected = false;
    let result = loop {
        let result = core.token(stamp).and_then(|token| {
            ui.stop=token;
            if corrected {
                if let Some(sender)=core.take_sender(stamp) {
                    ui.out=sender;
                }
                ui.request.previous=None;
                let prompt=format!("Review corrected intent. {}Recheck prior effects before continuing. New permissions required.\r\n{command}",core.prior_effects());
                if !matches!(ui.ask(prompt, None, None), Ok(Decision::Allow(None))) {
                    return Err("Correction paused. Review the new command and any partial effects.");
                }
                ui.stop.check()?;
            }
            run(&ui, command)
        });
        if matches!(&result,Ok(o) if !o.safe) {
            break result;
        }
        match core.replan() {
            Ok(Some((next, goal))) => {
                stamp = next;
                corrected = true;
                command = goal;
            }
            Ok(None) => break result,
            Err(e) => break Err(e),
        }
    };
    let success = matches!(&result,Ok(o) if o.safe) && !ui.stop.cancelled() && !core.uncertain();
    if success
        && matches!(
            ui.request.mode,
            Mode::TextProbe | Mode::StreamProbe | Mode::VisualProbe
        )
    {
        let _ = ui.tell(Message::Verified(ui.request.mode));
    }
    unsafe {
        CoUninitialize();
    }
    let mut outcome = match result {
        Ok(result) => result,
        Err(err) => Outcome {
            text: err.into(),
            safe: true,
        },
    };
    if !success {
        if core.snapshot().1 == super::core_live::State::UserTakeover {
            outcome
                .text
                .insert_str(0, "Interrupted · user took control. ");
        }
        let prior = core.prior_effects();
        if !prior.is_empty() {
            outcome.text.push_str("\r\n");
            outcome.text.push_str(&prior);
        }
    }
    if core.uncertain() {
        outcome
            .text
            .push_str("\r\nDispatch may have taken effect. Inspect the target before any retry.");
    }
    outcome.safe = core.finish(outcome.safe, success);
    if !outcome.safe {
        outcome
            .text
            .push_str("\r\nStopping · cleanup unconfirmed. New work disabled.");
    }
    outcome
}
fn run(ui: &JobUi, command: String) -> Fallible<Outcome> {
    let req = &ui.request;
    if matches!(
        req.mode,
        Mode::Answer | Mode::Inspect | Mode::Guide | Mode::Navigate
    ) {
        req.check()?;
        let core = coordinator();
        let s = core.current()?;
        core.gate(s, &binding::key(&req.choice, s), req.mode)?;
    }
    if !matches!(
        req.mode,
        Mode::Connection | Mode::TextProbe | Mode::StreamProbe | Mode::VisualProbe
    ) && !safe_text(&command)
    {
        return Err("Enter a command of up to 4096 bytes.");
    }
    if req.origin.is_some() {
        return super::session::run(ui, &command, req);
    }
    let intent = command.split_once(':').map_or(command.as_str(), |x| x.0);
    let head = intent.to_lowercase();
    let follow =
        head.contains("อีกจอ") || head.contains("other monitor") || head.contains("other screen");
    if req.mode == Mode::Local
        || (req.mode == Mode::Navigate
            && (display_intent(intent) || follow || super::notepad::requested(&command)))
    {
        check_local_intent(&command)?;
    }
    if !matches!(req.mode, Mode::Local | Mode::Navigate)
        || !(display_intent(intent) || follow)
        || (req.origin.is_some()
            && super::command::route(&command) != super::command::Intent::Display)
    {
        return super::session::run(ui, &command, req);
    }
    #[cfg(not(test))]
    if ui.destination().is_none() {
        return Err("Display requires a verified provider.");
    }
    let displays = layout()?;
    let primary = displays
        .displays()
        .iter()
        .position(|d| d.is_primary)
        .ok_or("No primary monitor")?;
    let selected = monitor_index(&command, primary, displays.displays().len(), req.previous)?;
    if displays.displays().len() > 1 {
        ui.tell(Message::Target(format!(
            "Requested monitor {:X}",
            displays.displays()[selected].id.0
        )))?;
        return Err("Monitor identified, but Settings selection cannot be matched safely. No resolution reported.");
    }
    req.check()?;
    standard_user()?;
    topology()?;
    let usage = Rc::new(RefCell::new(super::services::Usage::default()));
    let api = Rc::new(Automation::new()?);
    let slot = Rc::new(RefCell::new(None));
    let windows = || Windows {
        api: api.clone(),
        evidence: slot.clone(),
        stop: ui.stop.clone(),
        revision: 0,
    };
    let ports = AssistantPorts {
        provider: Planner {
            destination: ui.destination().cloned(),
            stop: ui.stop.clone(),
            usage: usage.clone(),
            evidence: slot.clone(),
        },
        screen: Capture(ui.stop.clone()),
        guard: windows(),
        input: windows(),
        audio: Disabled,
        transcriber: Disabled,
        overlay: OverlayState::new(),
        policy: PermissionLedger::new(),
    };
    let mut rt = Runtime::with_first_id(ports, JobId(ui.number));
    let job = rt
        .submit(UserRequest {
            text: command.clone(),
            source: CommandSource::Text,
        })
        .map_err(|_| "Submission failed")?;
    rt.start_cancellable(ui.stop.clone())
        .map_err(|_| "Cannot start job")?;
    let mut flow = Flow {
        goal: command,
        ui,
        rt,
        job,
        api,
        slot,
    };
    let result = flow.display().map(|mut text| {
        let u = usage.borrow();
        if u.calls > 0 {
            text.push_str(&binding::usage_text(&u))
        }
        text
    });
    flow.slot.borrow_mut().take();
    if let Ok(ref text) = result {
        if !ui.stop.cancelled() && flow.rt.complete_job(job).is_ok() {
            return Ok(Outcome {
                text: text.clone(),
                safe: true,
            });
        }
    }
    let reason = result.err().unwrap_or("Completion not confirmed");
    for _ in 0..3 {
        if flow.rt.shutdown().is_ok() {
            return Err(reason);
        }
    }
    Ok(Outcome {
        text: "Cleanup unconfirmed. Further actions disabled.".into(),
        safe: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        core::w,
        Win32::UI::{HiDpi::*, WindowsAndMessaging::*},
    };
    #[test]
    #[ignore = "Requires permission to open and capture Windows Settings locally"]
    fn live_display() {
        assert_eq!(
            std::env::var("ORBIT_LOCAL_DISPLAY_TEST").as_deref(),
            Ok("allow")
        );
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let launcher = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Orbit local acceptance launcher"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_TABSTOP,
                30,
                30,
                390,
                160,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let focus = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Start local test"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                20,
                20,
                180,
                60,
                Some(launcher),
                None,
                None,
                None,
            )
            .unwrap();
            let _ = SetForegroundWindow(launcher);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(focus));
            for _ in 0..1200 {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                if focused(id(launcher)).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let (out, rx) = channel();
            let ui = JobUi {
                orbit: id(launcher),
                out,

                request: Request {
                    origin: None,
                    mode: Mode::Local,
                    choice: Default::default(),
                    ready: Default::default(),
                    previous: None,
                },
                number: 1,
                stop: StopToken::default(),
            };
            let thread = std::thread::spawn(move || work(ui, COMMAND.into()));
            let mut approvals = 0;
            while !thread.is_finished() {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                if let Ok(event) = rx.recv_timeout(Duration::from_millis(25)) {
                    match event {
                        Message::Ask {
                            prompt,
                            preview,
                            reply,
                        } => {
                            eprintln!("{prompt}");
                            assert!(preview.is_none());
                            assert!(
                                prompt.starts_with("Local capture")
                                    || prompt.starts_with("Approve one click")
                            );
                            std::thread::sleep(Duration::from_millis(700));
                            reply.send(Decision::Allow(None)).unwrap();
                            approvals += 1;
                        }
                        Message::Verified(_) => panic!(),
                        Message::Status(msg) | Message::Target(msg) => eprintln!("{msg}"),
                    }
                }
            }
            DestroyWindow(launcher).unwrap();
            let outcome = thread.join().unwrap();
            eprintln!("{}", outcome.text);
            assert!(outcome.safe && outcome.text.contains("Verified in Settings"));
            assert_eq!(approvals, 2);
        }
    }
}
