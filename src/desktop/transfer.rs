//! One explicitly requested, read-back reference. No cross-job clipboard.
use super::{
    agent::{Mode, Op, Step},
    control::{interaction, Driver, Window},
    core_live::{
        coordinator, provider, workers::Sharing, Action, Capability, Stamp, StepProposal,
        TargetIdentity,
    },
    core_native, marks,
    semantic::Reference,
    worker::{Decision, JobUi},
    Fallible,
};
use std::time::{Duration, Instant};

pub(super) const REFUSED: &str =
    "Cannot verify the reference, permissions or blank editor. No further input.";
const MAX_AGE: Duration = Duration::from_secs(60);
#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;

pub(super) fn requested(goal: &str) -> bool {
    destination(goal).is_some()
}
pub(super) enum Destination {
    Notepad,
    Local(String),
}
pub(super) fn destination(goal: &str) -> Option<Destination> {
    let lower = goal.trim().to_ascii_lowercase();
    let s = lower.strip_prefix("please ").unwrap_or(&lower);
    let s = s.strip_suffix('.').unwrap_or(s);
    let to = s
        .strip_prefix("copy the visible reference from this local page to ")
        .or_else(|| s.strip_prefix("read the reference on this local page and enter it in "))?;
    if to == "a new blank notepad" {
        return Some(Destination::Notepad);
    }
    let app = to.strip_prefix("the blank local editor ")?;
    let stem = app.strip_suffix(".exe")?;
    ((2..=48).contains(&stem.len())
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !matches!(
            stem,
            "notepad" | "chrome" | "msedge" | "explorer" | "firefox"
        ))
    .then(|| Destination::Local(app.to_owned()))
}

pub(super) fn value(label: &str) -> Fallible<&str> {
    let code = label.strip_prefix("Reference: ").ok_or(REFUSED)?;
    let digits = code.strip_prefix("REF-").ok_or(REFUSED)?;
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(REFUSED);
    }
    Ok(code)
}

struct Binding {
    read: Stamp,
    approved: Option<Stamp>,
    source: TargetIdentity,
    target: Option<TargetIdentity>,
    value: String,
    started: Instant,
}
impl Binding {
    fn approved_write(
        &self,
        s: Stamp,
        target: &TargetIdentity,
        fresh: &str,
        proposed: &str,
    ) -> Fallible<()> {
        if self.approved != Some(s) || self.target.as_ref() != Some(target) {
            return Err(REFUSED);
        }
        self.check(s, target, fresh, proposed)
    }
    fn check(
        &self,
        now: Stamp,
        current: &TargetIdentity,
        fresh: &str,
        proposed: &str,
    ) -> Fallible<()> {
        // read -> reobserve for OpenApp -> verified open -> editor observation
        let (offset, expected) = match &self.target {
            None => (1, &self.source),
            Some(t) => (3, t),
        };
        if self.read.observation.checked_add(offset) != Some(now.observation)
            || (Stamp {
                observation: now.observation,
                ..self.read
            }) != now
            || self.started.elapsed() >= MAX_AGE
            || current != expected
            || fresh != self.value
            || proposed != self.value
        {
            return Err(REFUSED);
        }
        Ok(())
    }
}

pub(super) struct Transfer {
    binding: Binding,
    control: Reference,
}

impl Transfer {
    pub(super) fn read(
        control: Reference,
        ui: &JobUi,
        stamp: Stamp,
        source: &TargetIdentity,
        proposal: &Step,
    ) -> Fallible<Self> {
        let observed = control.read(&ui.stop)?;
        if proposal.operation != Op::Answer || proposal.text != observed {
            return Err(REFUSED);
        }
        Ok(Self {
            binding: Binding {
                read: stamp,
                approved: None,
                source: source.clone(),
                target: None,
                value: observed.to_owned(),
                started: Instant::now(),
            },
            control,
        })
    }
    pub(super) fn opened(&mut self, target: &TargetIdentity) -> Fallible<()> {
        if self.binding.target.is_some()
            || target.root == self.binding.source.root
            || target.focus == target.root
        {
            return Err(REFUSED);
        }
        self.binding.target = Some(target.clone());
        Ok(())
    }
    pub(super) fn check(
        &self,
        ui: &JobUi,
        s: Stamp,
        t: &TargetIdentity,
        grant: &Sharing,
    ) -> Fallible<()> {
        let core = coordinator();
        if !grant.desktop_wide() || !core.covered(s, t, Capability::Control)? {
            return Err(REFUSED);
        }
        let c = &ui.request.choice;
        core.gate(s, &provider::key(c, s), Mode::Navigate)?;
        let token = core.check_sample(grant, s, &provider::destination(c), t)?;
        self.binding
            .check(s, t, self.control.read(&token)?, &self.binding.value)?;
        token.check()
    }
    pub(super) fn confirm(
        &mut self,
        ui: &JobUi,
        s: Stamp,
        w: &Window,
        t: &TargetIdentity,
        grant: &Sharing,
    ) -> Fallible<String> {
        self.check(ui, s, t, grant)?;
        if self.binding.approved.is_some()
            || !w.matches(t)
            || self.binding.target.as_ref() != Some(t)
        {
            return Err(REFUSED);
        }
        w.transfer_target(&ui.stop)?;
        let code = &self.binding.value;
        let prompt=format!("Confirm this is a disposable offline editor and the reference is non-sensitive.\r\n{code}\r\n{}\r\nAllow this exact text from the reviewed page in this editor and the next request to {}? No save or submit.",w.name(),provider::destination(&ui.request.choice));
        coordinator().request(s, Capability::Control, || {
            match ui.ask(prompt, None, None)? {
                Decision::Allow(None) => Ok(()),
                _ => Err("Reference transfer declined. No typing."),
            }
        })?;
        self.check(ui, s, t, grant)?;
        w.transfer_target(&ui.stop)?;
        self.binding.approved = Some(s);
        Ok(format!("The user approved this exact literal for the focused blank editor only. Propose type with text {code} and evidence exact_text."))
    }
    pub(super) fn write(
        self,
        ui: &JobUi,
        d: &mut Driver,
        s: Stamp,
        grant: &Sharing,
        p: Step,
        activity: u32,
    ) -> Fallible<String> {
        let w = d.window;
        let core = coordinator();
        let t = core_native::desktop(w, &ui.stop)?;
        if p.operation != Op::Type || self.binding.target.as_ref() != Some(&t) {
            return Err(REFUSED);
        }
        self.check(ui, s, &t, grant)?;
        self.binding
            .approved_write(s, &t, self.control.read(&ui.stop)?, &p.text)?;
        let step = StepProposal {
            stamp: s,
            target: t.clone(),
            action: Action::Desktop(p.clone()),
        };
        core.review(&step)?;
        let one = core.approve(&step)?;
        let cursor = marks::Cursor::approach(w, &p, &ui.stop, activity)?;
        ui.pace()?;
        cursor.ready()?;
        self.check(ui, s, &t, grant)?;
        w.transfer_target(&ui.stop)?;
        if interaction()? != activity {
            return Err(REFUSED);
        }
        core.dispatch(one, &step, &core_native::desktop(w, &ui.stop)?, || {
            cursor.pulse()?;
            w.transfer_target(&ui.stop)?;
            self.binding
                .approved_write(s, &t, self.control.read(&ui.stop)?, &p.text)?;
            // The bytes come from the pinned control, never the model.
            d.append_verified("", &self.binding.value, activity)
        })?;
        let _verify = super::perf::span("verify");
        w.current(&ui.stop)?;
        if w.read()? != self.binding.value {
            return Err("Reference readback failed. Check partial input. No retry.");
        }
        core.verified(s)?;
        Ok("Verified editor and exact reference readback. Left unsaved.".into())
    }
}
