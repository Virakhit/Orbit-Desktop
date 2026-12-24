//! Admission for cancellable, scoped data work. No input worker exists.
//! A thread returns one bounded result. The event ring is only for progress.
use super::*;
use std::thread::{Scope as Threads, ScopedJoinHandle};

pub struct Permission {
    stamp: Stamp,
    capability: Capability,
    purpose: String,
    destination: String,
    target: Option<TargetIdentity>,
    issued: Instant,
}

pub struct Sharing {
    permit: Permission,
    width: u32,
    height: u32,
    media_type: String,
    mask: Vec<bool>,
    desktop: bool,
}

impl Sharing {
    pub fn desktop_wide(&self) -> bool {
        self.desktop
    }
}

pub fn validate_preview(original: &ScreenFrame, preview: &ScreenFrame) -> Fallible<()> {
    let pixels = u64::from(original.width) * u64::from(original.height);
    if pixels == 0
        || pixels > 16_777_216
        || original.bytes.len() as u64 != pixels * 4
        || preview.width != original.width
        || preview.height != original.height
        || preview.media_type != original.media_type
        || preview.bytes.len() != original.bytes.len()
        || preview
            .bytes
            .as_chunks::<4>()
            .0
            .iter()
            .zip(original.bytes.as_chunks::<4>().0.iter())
            .any(|(p, o)| p != o && *p != [0; 4])
    {
        return Err("Preview mismatch. No sharing.");
    }
    Ok(())
}

impl SessionCoordinator {
    /// Called by the owner after consent. The adapter receives a token only.
    pub(in crate::desktop) fn permit(
        &self,
        s: Stamp,
        capability: Capability,
        purpose: &str,
        destination: &str,
    ) -> Fallible<Permission> {
        let i = self.lock();
        let a = i.check(s)?;
        if !safe_text(purpose)
            || !safe_text(destination)
            || matches!(capability, Capability::Control | Capability::Consequential)
            || (matches!(capability, Capability::Microphone | Capability::RemoteAudio) && a.muted)
            || (matches!(
                capability,
                Capability::LocalCapture | Capability::RemoteImage | Capability::Annotate
            ) && a.target.is_none())
            || (capability == Capability::RemoteImage && a.observation.is_none())
        {
            return Err("Missing or unsupported permission.");
        }
        Ok(Permission {
            stamp: s,
            capability,
            purpose: purpose.into(),
            destination: destination.into(),
            target: a.target.clone(),
            issued: Instant::now(),
        })
    }
    pub fn revoke(&self) {
        let mut i = self.lock();
        i.access = Access::default();
        i.cancel(State::Stopping);
    }
    fn validate(a: &Active, g: &Permission, lane: Lane, destination: &str) -> Fallible<()> {
        if g.stamp != a.stamp
            || g.target != a.target
            || g.purpose.is_empty()
            || g.destination != destination
            || g.issued.elapsed() >= TIMEOUT
            || (a.muted && matches!(lane, Lane::Mic | Lane::Asr))
            || !matches!(
                (g.capability, lane),
                (Capability::Microphone, Lane::Mic)
                    | (Capability::RemoteAudio, Lane::Asr)
                    | (
                        Capability::LocalCapture | Capability::Annotate,
                        Lane::Observation
                    )
                    | (Capability::Text | Capability::RemoteImage, Lane::Provider)
            )
        {
            return Err(STALE);
        }
        Ok(())
    }
    pub(in crate::desktop) fn admit(
        &self,
        g: Permission,
        lane: Lane,
        destination: &str,
    ) -> Fallible<()> {
        let mut i = self.lock();
        Self::validate(i.check(g.stamp)?, &g, lane, destination)?;
        if matches!(lane, Lane::Provider | Lane::Asr) {
            i.active.as_mut().unwrap().sent = true;
        }
        Ok(())
    }
    /// No unbounded submissions. A lane remains occupied until its worker
    /// returns. Scoped joins prevent a stalled operation outliving its owner.
    pub(in crate::desktop) fn spawn<'scope, 'env, T: Send + 'scope>(
        &'scope self,
        scope: &'scope Threads<'scope, 'env>,
        lane: Lane,
        g: Permission,
        destination: &str,
        run: impl FnOnce(&StopToken) -> Fallible<T> + Send + 'scope,
    ) -> Fallible<ScopedJoinHandle<'scope, Fallible<T>>> {
        let s = g.stamp;
        let token = {
            let mut i = self.lock();
            let a = i.check(s)?;
            Self::validate(a, &g, lane, destination)?;
            if a.workers[lane as usize].is_some() {
                return Err("Lane busy. Backpressure.");
            }
            if matches!(lane, Lane::Mic | Lane::Asr) && a.uncertain {
                i.cancel(State::UserTakeover);
                return Err("Interrupted during dispatch. Check partial work first.");
            }
            let token = a.token.child();
            let a = i.active.as_mut().unwrap();
            a.workers[lane as usize] = Some(token.clone());
            if matches!(lane, Lane::Provider | Lane::Asr) {
                a.sent = true;
            }
            if matches!(lane, Lane::Mic | Lane::Asr) {
                a.speech = true;
                a.pending = None;
                i.transition(if lane == Lane::Mic {
                    State::Listening
                } else {
                    State::Transcribing
                });
            }
            token
        };
        Ok(scope.spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                token.check()?;
                run(&token)
            }));
            let mut i = self.lock();
            let a = i.active.as_mut().ok_or(STALE)?;
            a.workers[lane as usize] = None;
            let Ok(result) = result else {
                a.cleanup_failed = true;
                i.cancel(State::Stopping);
                return Err("Worker failed. Cleanup unconfirmed.");
            };
            if lane == Lane::Mic && result.is_err() {
                a.cleanup_failed = true;
                i.cancel(State::Stopping);
                return Err("Mic release unconfirmed. New work disabled.");
            }
            token.check()?;
            i.check(s)?;
            result
        }))
    }
    pub fn publish(&self, s: Stamp, lane: Lane, event: Event) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(s)?;
        match (&event, lane) {
            (Event::PartialTranscript(t) | Event::FinalTranscript(t), Lane::Asr)
                if !a.muted && safe_text(t) =>
            {
                if a.uncertain {
                    i.cancel(State::UserTakeover);
                    i.emit(event);
                    return Ok(());
                }
                let a = i.active.as_mut().unwrap();
                a.speech = true;
                a.pending = None;
            }
            (Event::TextDelta(t), Lane::Provider) if t.len() <= 4096 => {}
            _ => return Err("Invalid worker event"),
        }
        if i.events.len() == CAPACITY {
            return Err("Progress queue full");
        }
        i.emit(event);
        Ok(())
    }
    /// Opt-in is independent of one-shot review. Black pixels are retained
    /// as a conservative mask even when already black in the original.
    pub fn continuous(
        &self,
        s: Stamp,
        destination: &str,
        source: &ScreenFrame,
        preview: &ScreenFrame,
        opt_in: bool,
    ) -> Fallible<Sharing> {
        if !opt_in {
            return Err("Continuous sharing is off.");
        }
        validate_preview(source, preview)?;
        {
            let i = self.lock();
            let bounds = i.check(s)?.target.as_ref().ok_or(STALE)?.rect;
            if (source.width, source.height) != (bounds.width, bounds.height)
                || source.media_type != "image/bgra"
            {
                return Err(STALE);
            }
        }
        let mask: Vec<_> = preview
            .bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| *p == [0; 4])
            .collect();

        let permit = self.permit(
            s,
            Capability::RemoteImage,
            "continuous masked preview",
            destination,
        )?;
        Ok(Sharing {
            permit,
            width: source.width,
            height: source.height,
            media_type: source.media_type.clone(),
            mask,
            desktop: false,
        })
    }
    // Called only for the distinct cross-window sharing decision. User masks
    // belong to the original frame and cannot safely be mapped to another app.
    pub fn desktop_sharing(
        &self,
        s: Stamp,
        dest: &str,
        source: &ScreenFrame,
        preview: &ScreenFrame,
    ) -> Fallible<Sharing> {
        if !self.desktop_wide() || preview != source {
            return Err("Desktop sharing requires a separately reviewed unmasked preview.");
        }
        let mut grant = self.continuous(s, dest, source, preview, true)?;
        grant.desktop = true;
        Ok(grant)
    }
    pub fn follow_switch(
        &self,
        g: &mut Sharing,
        old: &TargetIdentity,
        new: &TargetIdentity,
    ) -> Fallible<bool> {
        if !g.desktop {
            return Ok(false);
        }
        let i = self.lock();
        let a = i.active.as_ref().ok_or(STALE)?;
        let s = a.stamp;
        i.check(s)?;
        if !i.access.desktop
            || g.permit.target.as_ref() != Some(old)
            || a.target.as_ref() != Some(new)
            || a.uncertain
            || a.observation.is_some()
            || i.state != State::Observing
            || (Stamp {
                observation: s.observation,
                ..g.permit.stamp
            }) != s
            || g.permit.issued.elapsed() >= TIMEOUT
        {
            return Err(STALE);
        }
        g.permit.target = Some(new.clone());
        g.width = new.rect.width;
        g.height = new.rect.height;
        g.mask.clear();
        Ok(true)
    }
    /// Only an already verified renderer focus change on this exact window
    /// can retain the mask. Never transfer a grant across windows or jobs.
    pub(in crate::desktop) fn follow_field(
        &self,
        g: &mut Sharing,
        old: &TargetIdentity,
        current: &TargetIdentity,
    ) -> Fallible<()> {
        let i = self.lock();
        let s = i.active.as_ref().ok_or(STALE)?.stamp;
        let a = i.check(s)?;
        let mut expected = old.clone();
        expected.focus = current.focus;
        if a.target.as_ref() != Some(current)
            || expected != *current
            || a.uncertain
            || a.observation.is_some()
            || g.permit.target.as_ref() != Some(old)
            || (Stamp {
                observation: s.observation,
                ..g.permit.stamp
            }) != s
        {
            return Err(STALE);
        }
        g.permit.target = Some(current.clone());
        Ok(())
    }
    pub(in crate::desktop) fn check_sample(
        &self,
        g: &Sharing,
        s: Stamp,
        destination: &str,
        current: &TargetIdentity,
    ) -> Fallible<StopToken> {
        let i = self.lock();
        let a = i.check(s)?;
        // Only a Sharing object can span observations. A generic
        // Permission is always bound to one exact revision.
        let issued = g.permit.stamp;
        if issued.observation > s.observation
            || (Stamp {
                observation: s.observation,
                ..issued
            }) != s
        {
            return Err(STALE);
        }
        let renewed = Permission {
            stamp: s,
            capability: g.permit.capability,
            purpose: g.permit.purpose.clone(),
            destination: g.permit.destination.clone(),
            target: g.permit.target.clone(),
            issued: g.permit.issued,
        };
        Self::validate(a, &renewed, Lane::Provider, destination)?;
        if a.target.as_ref() != Some(current)
            || a.observation.is_none()
            || a.uncertain
            || (g.desktop && !i.access.desktop)
        {
            return Err(STALE);
        }
        Ok(a.token.clone())
    }
    pub fn sample(
        &self,
        g: &Sharing,
        s: Stamp,
        destination: &str,
        current: &TargetIdentity,
        frame: &ScreenFrame,
    ) -> Fallible<ScreenFrame> {
        let token = self.check_sample(g, s, destination, current)?;
        if frame.width != g.width
            || frame.height != g.height
            || frame.media_type != g.media_type
            || frame.bytes.len() as u64 != 4 * u64::from(g.width) * u64::from(g.height)
            || (!g.desktop && frame.bytes.len() != 4 * g.mask.len())
        {
            return Err(STALE);
        }
        let _mask = crate::desktop::perf::span("mask");
        let mut masked = frame.clone();
        for (p, hide) in masked.bytes.as_chunks_mut::<4>().0.iter_mut().zip(&g.mask) {
            if *hide {
                p.fill(0)
            }
        }
        token.check()?;
        self.capture(s, current)?;
        Ok(masked)
    }
}
