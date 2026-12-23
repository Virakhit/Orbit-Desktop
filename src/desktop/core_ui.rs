//! Inert panel projection. Neither model text nor this event stream carries grants.
use super::{
    core_live::{coordinator, Action, Event, SessionCoordinator, Stamp, State},
    ui::presentation as panel,
};
type Projection = (panel::Stamp, panel::Stamp, panel::Event);
fn stamp(s: Stamp) -> panel::Stamp {
    panel::Stamp {
        session: s.session.0,
        job: s.job.0,
        intent: s.intent,
        observation: s.observation,
        epoch: s.epoch,
    }
}
pub(super) fn poll() -> Option<Projection> {
    poll_from(coordinator())
}
pub(super) fn poll_from(core: &SessionCoordinator) -> Option<Projection> {
    let received = core.poll()?;
    let current = core.snapshot().0?;
    use panel::Event as Ui;
    let event = match received.event {
        Event::State(state) => Ui::State(match state {
            State::Idle => panel::State::Idle,
            State::Listening => panel::State::Listening,
            State::Transcribing => panel::State::Transcribing,
            State::Understanding => panel::State::Understanding,
            State::Observing => panel::State::Observing,
            State::Planning => panel::State::Planning,
            State::Approval => panel::State::Approval,
            State::Executing => panel::State::Executing,
            State::Verifying => panel::State::Verifying,
            State::Waiting => panel::State::Waiting,
            State::Paused => panel::State::Paused,
            State::UserTakeover => panel::State::UserTakeover,
            State::Stopping => panel::State::Stopping,
            State::Stopped => panel::State::Stopped,
            State::Failed => panel::State::Failed,
            State::Completed => panel::State::Completed,
        }),
        Event::PartialTranscript(t) => Ui::PartialTranscript(t),
        Event::FinalTranscript(t) => Ui::FinalTranscript(t),
        Event::TextDelta(t) => Ui::TextDelta(t),
        Event::ObservationReady => Ui::ObservationReady,
        Event::ProposalReady(p) => {
            let operation = match p.action {
                Action::Display(_) => "Display navigation".to_owned(),
                Action::Desktop(step) => format!("{:?}", step.operation),
            };
            Ui::ProposalReady(format!(
                "Job {} · window {} · {operation} · review required",
                p.stamp.job.0, p.target.root.0
            ))
        }
        Event::ApprovalNeeded(_) => Ui::ApprovalNeeded,
        Event::UserTakeover => Ui::UserTakeover,
        Event::StopRequested => Ui::StopRequested,
        Event::CleanupResult(clean) => Ui::CleanupResult(clean),
    };
    Some((stamp(current), stamp(received.stamp), event))
}
