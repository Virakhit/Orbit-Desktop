//! Display-only projection of the frozen C1 envelope. No grants, action
//! execution or interpretation of streamed text. v1 has one channel per job.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::desktop) struct Stamp {
    pub session: u64,
    pub job: u64,
    pub intent: u64,
    pub observation: u64,
    pub epoch: u64,
}

// Includes states/events supplied only by core_live after integration.
#[allow(dead_code)]
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::desktop) enum State {
    #[default]
    Idle,
    Listening,
    Transcribing,
    Understanding,
    Observing,
    Planning,
    Approval,
    Executing,
    Verifying,
    Waiting,
    Paused,
    UserTakeover,
    Stopping,
    Stopped,
    Failed,
    Completed,
    // A v1 Outcome reports cleanup, not success.
    Review,
}
#[allow(dead_code)]
pub(in crate::desktop) enum Event {
    State(State),
    PartialTranscript(String),
    FinalTranscript(String),
    TextDelta(String),
    ObservationReady,
    ProposalReady(String),
    ApprovalNeeded,
    UserTakeover,
    Correction,
    Pause,
    StopRequested,
    CleanupResult(bool),
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::desktop) enum DecisionState {
    #[default]
    None,
    Pending,
    Approved,
    Denied,
}
#[derive(Default)]
pub(in crate::desktop) struct View {
    stamp: Option<Stamp>,
    pub state: State,
    pub decision: DecisionState,
    pub stream: String,
    pub transcript: String,
    pub preview: String,
    final_voice: bool,
    released: bool,
    closing: bool,
    verified_completion: bool,
    paused: bool,
    pub unconfirmed: bool,
}
impl View {
    pub fn begin(&mut self, stamp: Stamp) -> bool {
        if self
            .stamp
            .is_some_and(|old| !self.released || stamp.epoch <= old.epoch)
        {
            return false;
        }
        *self = Self {
            stamp: Some(stamp),
            state: State::Understanding,
            ..Self::default()
        };
        true
    }
    pub fn decide(&mut self, stamp: Stamp, allow: bool) -> bool {
        if self.stamp != Some(stamp)
            || self.decision != DecisionState::Pending
            || self.closing
            || self.released
        {
            return false;
        }
        self.decision = if allow {
            DecisionState::Approved
        } else {
            DecisionState::Denied
        };
        self.state = State::Waiting;
        self.preview.clear();
        true
    }
    pub fn apply(&mut self, stamp: Stamp, event: Event) -> bool {
        if self.stamp != Some(stamp)
            || self.released
            || (self.closing && !matches!(event, Event::CleanupResult(_) | Event::StopRequested))
        {
            return false;
        }
        match event {
            Event::CleanupResult(ok) => {
                self.unconfirmed = !ok;
                self.released = ok;
                self.decision = DecisionState::None;
                self.preview.clear();
                self.transcript.clear();
                self.stream.clear();
                self.state = if !ok {
                    self.closing = true;
                    State::Stopping
                } else if self.paused {
                    State::Paused
                } else if self.closing {
                    State::Stopped
                } else if self.verified_completion {
                    State::Completed
                } else if self.state == State::Failed {
                    self.state
                } else {
                    State::Review
                };
            }
            Event::Correction
            | Event::Pause
            | Event::StopRequested
            | Event::UserTakeover
            | Event::State(State::UserTakeover | State::Paused | State::Stopping) => {
                self.closing = true;
                self.paused = matches!(event, Event::Pause | Event::State(State::Paused));
                self.state = if matches!(
                    event,
                    Event::UserTakeover | Event::State(State::UserTakeover)
                ) {
                    State::UserTakeover
                } else {
                    State::Stopping
                };
                self.decision = DecisionState::None;
                self.preview.clear();
                self.transcript.clear();
                self.stream.clear();
            }
            _ if self.decision == DecisionState::Pending || self.verified_completion => {
                return false
            }
            Event::State(State::Stopped) => return false,
            Event::State(State::Completed) => {
                self.verified_completion = true;
                self.state = State::Verifying;
            }
            Event::State(s) => self.state = s,
            Event::ApprovalNeeded => {
                self.state = State::Approval;
                self.decision = DecisionState::Pending;
            }
            Event::ObservationReady => self.state = State::Planning,
            Event::ProposalReady(description) => {
                if description.len() > 8192 {
                    return false;
                }
                self.transcript.clear();
                self.preview = description;
                self.state = State::Verifying;
            }
            Event::PartialTranscript(s) | Event::FinalTranscript(s)
                if self.final_voice || s.len() > 16384 =>
            {
                return false
            }
            Event::PartialTranscript(s) => {
                self.transcript = s;
                self.state = State::Listening
            }
            Event::FinalTranscript(s) => {
                self.final_voice = true;
                self.transcript = s;
                self.state = State::Review
            }
            Event::TextDelta(s) => {
                if s.len() > 65536 - self.stream.len() {
                    return false;
                }
                if !s.is_empty() {
                    self.transcript.clear();
                    self.preview.clear();
                    self.stream.push_str(&s);
                }
            }
        }
        true
    }
}

/// A request for scoped review, never an authorization. C1 must independently
/// bind target identity, retention, expiry, sampling limit and destination.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::desktop) struct ShareScope {
    pub stamp: Stamp,
    pub source: String,
    pub destination: String,
    pub purpose: String,
    pub size: (u32, u32),
    pub masks: Vec<[u32; 4]>,
}
#[derive(Default)]
pub(in crate::desktop) struct ShareRequest(Option<ShareScope>);
impl ShareRequest {
    pub fn request(&mut self, s: &ShareScope, reviewed: bool) -> bool {
        self.0 = None;
        if reviewed
            && s.stamp.session != 0
            && !s.source.is_empty()
            && !s.destination.is_empty()
            && !s.purpose.is_empty()
            && s.size.0 > 0
            && s.size.1 > 0
            && s.masks.len() < 128
            && s.masks
                .iter()
                .all(|&[l, t, r, b]| l < r && t < b && r <= s.size.0 && b <= s.size.1)
        {
            self.0 = Some(s.clone());
        }
        self.0.is_some()
    }
    pub fn matches(&mut self, s: &ShareScope) -> bool {
        if self.0.as_ref() != Some(s) {
            self.0 = None;
        }
        self.0.is_some()
    }
}

pub(super) fn current_event(job: u64, snapshot: Stamp, received: Stamp) -> bool {
    snapshot.job == job && snapshot == received
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stamp() -> Stamp {
        Stamp {
            session: 2,
            job: 3,
            intent: 4,
            observation: 5,
            epoch: 6,
        }
    }
    #[test]
    fn stale_epoch_target_and_late_stream_cannot_mutate_next_task() {
        let mut v = View::default();
        let s = stamp();
        assert!(v.begin(s));
        for old in [
            Stamp { epoch: 5, ..s },
            Stamp { session: 1, ..s },
            Stamp { job: 1, ..s },
            Stamp { intent: 1, ..s },
            Stamp {
                observation: 1,
                ..s
            },
        ] {
            assert!(!v.apply(old, Event::TextDelta("late".into())));
        }
        assert!(v.apply(s, Event::TextDelta("ไทย".into())));
        assert!(v.apply(s, Event::TextDelta(" OK".into())));
        assert_eq!(v.stream, "ไทย OK");
        assert_ne!(v.state, State::Completed);
        v.apply(s, Event::StopRequested);
        assert!(!v.apply(s, Event::TextDelta("x".into())));
        assert!(!v.apply(s, Event::State(State::Completed)));
    }
    #[test]
    fn single_pending_decision_cannot_cross_correction_or_repeat() {
        let mut v = View::default();
        let s = stamp();
        v.begin(s);
        v.apply(s, Event::ApprovalNeeded);
        assert_eq!(v.decision, DecisionState::Pending);
        assert!(v.decide(s, true));
        assert!(!v.decide(s, true));
        assert_eq!(v.decision, DecisionState::Approved);
        v.apply(s, Event::ApprovalNeeded);
        assert!(v.decide(s, false));
        assert_eq!(v.decision, DecisionState::Denied);
        v.apply(s, Event::State(State::Executing));
        v.apply(s, Event::Correction);
        assert!(!v.apply(s, Event::ApprovalNeeded));
        assert!(!v.decide(s, true));
    }
    #[test]
    fn queue_switch_requires_proof_and_new_stamp() {
        let s = stamp();
        let next = Stamp {
            job: 4,
            epoch: 7,
            ..s
        };
        let mut v = View::default();
        v.begin(s);
        v.apply(s, Event::StopRequested);
        assert!(!v.begin(next));
        v.apply(s, Event::CleanupResult(false));
        assert_eq!(v.state, State::Stopping);
        assert!(!v.begin(next));
        assert!(!v.apply(next, Event::CleanupResult(true)));
        v.apply(s, Event::CleanupResult(true));
        assert_eq!(v.state, State::Stopped);
        assert!(!v.begin(s));
        assert!(v.begin(next));
        assert!(!v.apply(s, Event::UserTakeover));
    }
    #[test]
    fn voice_partials_are_replaceable_and_never_commands() {
        let s = stamp();
        let mut v = View::default();
        v.begin(s);
        v.apply(s, Event::State(State::Listening));
        v.apply(s, Event::PartialTranscript("A".into()));
        v.apply(s, Event::PartialTranscript("B".into()));
        assert_eq!(v.transcript, "B");
        v.apply(s, Event::FinalTranscript("ชี้ B".into()));
        assert!(!v.apply(s, Event::PartialTranscript("A".into())));
        assert_eq!(v.transcript, "ชี้ B");
        assert_ne!(v.state, State::Executing);
        v.apply(s, Event::UserTakeover);
        assert!(!v.apply(s, Event::ApprovalNeeded));
    }
    #[test]
    fn scope_expansion_or_mask_edit_cancels_continuous_request() {
        let s = ShareScope {
            stamp: stamp(),
            source: "a".into(),
            destination: "m".into(),
            purpose: "guide".into(),
            size: (80, 90),
            masks: vec![],
        };
        for changed in [
            ShareScope {
                source: "b".into(),
                ..s.clone()
            },
            ShareScope {
                destination: "x".into(),
                ..s.clone()
            },
            ShareScope {
                size: (81, 90),
                ..s.clone()
            },
            ShareScope {
                masks: vec![[1, 1, 2, 2]],
                ..s.clone()
            },
        ] {
            let mut request = ShareRequest::default();
            assert!(!request.request(&s, false));
            assert!(request.request(&s, true));
            assert!(request.matches(&s));
            assert!(!request.matches(&changed));
            assert!(!request.matches(&s));
        }
    }
}

#[cfg(test)]
#[test]
fn coordinator_events_must_match_both_snapshot_and_active_job() {
    let s = Stamp {
        job: 12,
        session: 3,
        intent: 1,
        epoch: 4,
        observation: 2,
    };
    assert!(current_event(12, s, s));
    assert!(!current_event(10, s, s));
    assert!(!current_event(
        12,
        s,
        Stamp {
            observation: 1,
            ..s
        }
    ));
    assert!(!current_event(12, s, Stamp { epoch: 3, ..s }));
}

#[cfg(test)]
#[test]
fn final_voice_yields_to_text_and_worker_success_waits_for_cleanup() {
    let s = Stamp {
        job: 1,
        session: 1,
        epoch: 1,
        observation: 1,
        intent: 1,
    };
    let mut v = View::default();
    assert!(v.begin(s));
    assert!(v.apply(s, Event::FinalTranscript("where?".into())));
    assert!(v.apply(s, Event::TextDelta("Over here".into())));
    assert!(v.transcript.is_empty());
    assert!(v.apply(s, Event::State(State::Completed)));
    assert_ne!(v.state, State::Completed);
    v.apply(s, Event::CleanupResult(false));
    assert_eq!(v.state, State::Stopping);
}
