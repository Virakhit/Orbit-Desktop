//! Deterministic, self-contained mock contract for cancellation and quiescence.
//!
//! This file deliberately does not use the production runtime or any adapter.
//! It models one race boundary explicitly: a dispatch gate belongs to a job
//! epoch, and only a closed gate plus matching acknowledgements for every
//! registered operation and acquired resource can produce a quiescent result.
//!
//! Every `adapter_step` and `expire_stop_budget` call is a manually released
//! test gate, not a thread or a wall-clock event. A cooperative fake checks
//! cancellation before its next step. An `IgnoresCancel` fake represents a
//! call that has already entered code which cannot observe cancellation; it
//! keeps running until another manually released step completes it.
//!
//! Passing these tests is evidence about this model's invariants only. It is
//! not evidence that a Windows input, capture, audio, or provider backend can
//! stop, release resources, or quiesce within any bounded real time.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct EpochId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct OpId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct ObligationId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CancelReason {
    UserStop,
    FocusLost,
    PermissionWithdrawn,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    Open,
    Closed(CancelReason),
}

/// How a fake adapter behaves once its operation has started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdapterMode {
    /// Check the epoch gate before each manually released safe point.
    Cooperative,
    /// Model an operation already inside non-cancellable code. It ignores the
    /// gate and produces its terminal receipt only when its script completes.
    IgnoresCancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ResourceKind {
    CtrlKey,
    Microphone,
    OverlayCue,
    CaptureBuffer,
    RequestBuffer,
}

impl ResourceKind {
    /// Label recorded when a fake step acquires this resource.
    fn acquired_effect(self) -> &'static str {
        match self {
            Self::CtrlKey => "hold Ctrl",
            Self::Microphone => "open microphone capture",
            Self::OverlayCue => "show overlay cue",
            Self::CaptureBuffer => "retain capture buffer",
            Self::RequestBuffer => "retain request buffer",
        }
    }
}

/// One manually released adapter step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptStep {
    /// Acquire a resource that must later receive a release receipt. The fake
    /// release backend fails this many times before succeeding.
    Acquire {
        resource: ResourceKind,
        failures_before_success: u32,
    },
    /// A synthetic observable effect. The string is fixture data, never a
    /// sensitive payload or an instruction to execute anything.
    Effect(&'static str),
}

/// Synthetic result carried by a completed fake operation. None of these
/// values is executed, submitted, logged outside this test, or sent anywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OpResult {
    ProposedActions(Vec<&'static str>),
    Observation(&'static str),
    InputCompleted(Vec<&'static str>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OpTerminal {
    Completed {
        result: OpResult,
        applied: Vec<&'static str>,
    },
    CancelledAtSafePoint {
        reason: CancelReason,
        applied: Vec<&'static str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpReceipt {
    epoch: EpochId,
    op: OpId,
    terminal: OpTerminal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Operation {
    id: OpId,
    epoch: EpochId,
    mode: AdapterMode,
    result: OpResult,
    script: Vec<ScriptStep>,
    cursor: usize,
    applied: Vec<&'static str>,
    /// Set by the fake adapter when it reaches a terminal point. The receipt
    /// is still pending until the coordinator accepts the matching message.
    terminal: Option<OpTerminal>,
    acknowledged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ObligationState {
    Pending,
    Released { attempt: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Obligation {
    id: ObligationId,
    epoch: EpochId,
    resource: ResourceKind,
    attempts: u32,
    max_attempts: u32,
    failures_remaining: u32,
    state: ObligationState,
}

impl Obligation {
    fn is_pending(&self) -> bool {
        matches!(self.state, ObligationState::Pending)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EffectEvent {
    epoch: EpochId,
    op: OpId,
    effect: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EpochRecord {
    epoch: EpochId,
    gate: Gate,
    /// Set only by an explicit manual deadline step in these tests.
    deadline_expired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StopAcceptance {
    epoch: EpochId,
    reason: CancelReason,
    already_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseReceipt {
    epoch: EpochId,
    obligation: ObligationId,
    attempt: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ReleaseError {
    AlreadyReleased(ObligationId),
    RetryBudgetExhausted {
        obligation: ObligationId,
        attempts: u32,
        max_attempts: u32,
    },
    BackendFailure {
        obligation: ObligationId,
        attempt: u32,
        message: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct CleanupPass {
    released: Vec<ReleaseReceipt>,
    failed: Vec<(ObligationId, ReleaseError)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ModelError {
    NoActiveEpoch,
    EpochStillActive(EpochId),
    PreviousEpochNotQuiescent {
        epoch: EpochId,
        pending_ops: Vec<OpId>,
        pending_releases: Vec<ObligationId>,
    },
    NotStarted {
        epoch: EpochId,
        reason: CancelReason,
    },
    UnknownOperation(OpId),
    OperationAlreadyTerminal(OpId),
    UnknownEpoch(EpochId),
    OperationNotAcknowledged {
        epoch: EpochId,
        pending_ops: Vec<OpId>,
    },
    NotStopping(EpochId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AdapterStep {
    Applied { op: OpId, effect: &'static str },
    Terminal(OpReceipt),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ReceiptDecision {
    Accepted {
        epoch: EpochId,
        op: OpId,
        terminal: OpTerminal,
    },
    IgnoredStaleEpoch {
        receipt_epoch: EpochId,
        current_epoch: Option<EpochId>,
    },
    IgnoredDuplicate {
        epoch: EpochId,
        op: OpId,
    },
    InvalidReceipt {
        op: OpId,
        reason: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct QuiescenceCertificate {
    epoch: EpochId,
    reason: CancelReason,
    acknowledged_ops: Vec<OpId>,
    released_obligations: Vec<ObligationId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum StopProjection {
    Idle,
    Running {
        epoch: EpochId,
        active_ops: Vec<OpId>,
    },
    Stopping {
        epoch: EpochId,
        pending_ops: Vec<OpId>,
        pending_releases: Vec<ObligationId>,
    },
    StopUnconfirmed {
        epoch: EpochId,
        pending_ops: Vec<OpId>,
        pending_releases: Vec<ObligationId>,
        exhausted_releases: Vec<ObligationId>,
    },
    Stopped {
        certificate: QuiescenceCertificate,
    },
}

/// One deterministic control-plane model with gated fake adapters.
struct QuiescenceModel {
    next_epoch: u64,
    next_op: u64,
    next_obligation: u64,
    max_release_attempts: u32,
    epochs: BTreeMap<EpochId, EpochRecord>,
    ops: BTreeMap<OpId, Operation>,
    obligations: BTreeMap<ObligationId, Obligation>,
    current_epoch: Option<EpochId>,
    effect_trace: Vec<EffectEvent>,
}

impl QuiescenceModel {
    fn new(max_release_attempts: u32) -> Self {
        assert!(
            max_release_attempts > 0,
            "a release budget must allow at least one attempt"
        );
        Self {
            next_epoch: 1,
            next_op: 1,
            next_obligation: 1,
            max_release_attempts,
            epochs: BTreeMap::new(),
            ops: BTreeMap::new(),
            obligations: BTreeMap::new(),
            current_epoch: None,
            effect_trace: Vec::new(),
        }
    }

    /// Opens the next epoch only when the previous one is closed and confirmed
    /// quiescent. No stale operation or release may cross this boundary.
    fn open_epoch(&mut self) -> Result<EpochId, ModelError> {
        if let Some(current) = self.current_epoch {
            let gate = self
                .epochs
                .get(&current)
                .expect("current epoch has a record")
                .gate;
            if matches!(gate, Gate::Open) {
                return Err(ModelError::EpochStillActive(current));
            }
            let pending_ops = self.pending_ops(current);
            let pending_releases = self.pending_obligations(current);
            if !pending_ops.is_empty() || !pending_releases.is_empty() {
                return Err(ModelError::PreviousEpochNotQuiescent {
                    epoch: current,
                    pending_ops,
                    pending_releases,
                });
            }
        }

        let epoch = EpochId(self.next_epoch);
        self.next_epoch += 1;
        self.epochs.insert(
            epoch,
            EpochRecord {
                epoch,
                gate: Gate::Open,
                deadline_expired: false,
            },
        );
        self.current_epoch = Some(epoch);
        Ok(epoch)
    }

    /// Atomically closes the open gate. This never waits for an adapter and
    /// never resets a previous stop, its reason, or its deadline.
    fn request_stop(&mut self, reason: CancelReason) -> Result<StopAcceptance, ModelError> {
        let epoch = self.current_epoch.ok_or(ModelError::NoActiveEpoch)?;
        let record = self.epochs.get_mut(&epoch).expect("current epoch exists");
        match record.gate {
            Gate::Closed(existing) => Ok(StopAcceptance {
                epoch,
                reason: existing,
                already_requested: true,
            }),
            Gate::Open => {
                record.gate = Gate::Closed(reason);
                Ok(StopAcceptance {
                    epoch,
                    reason,
                    already_requested: false,
                })
            }
        }
    }

    /// Registration is the dispatch linearization point. If stop has already
    /// closed the epoch, this returns `NotStarted` and creates no operation.
    fn register_op(
        &mut self,
        result: OpResult,
        script: Vec<ScriptStep>,
        mode: AdapterMode,
    ) -> Result<OpId, ModelError> {
        let epoch = self.current_epoch.ok_or(ModelError::NoActiveEpoch)?;
        let gate = self.epochs.get(&epoch).expect("current epoch exists").gate;
        if let Gate::Closed(reason) = gate {
            return Err(ModelError::NotStarted { epoch, reason });
        }

        let op = OpId(self.next_op);
        self.next_op += 1;
        self.ops.insert(
            op,
            Operation {
                id: op,
                epoch,
                mode,
                result,
                script,
                cursor: 0,
                applied: Vec::new(),
                terminal: None,
                acknowledged: false,
            },
        );
        Ok(op)
    }

    /// Manually advances one gated fake-adapter step.
    ///
    /// For `Cooperative`, reaching a step while the gate is closed yields a
    /// terminal `CancelledAtSafePoint` receipt before any further effect. For
    /// `IgnoresCancel`, the script continues even after stop until its caller
    /// releases the gate for the next step or the final step.
    fn adapter_step(&mut self, op: OpId) -> Result<AdapterStep, ModelError> {
        let (epoch, mode, already_terminal) = match self.ops.get(&op) {
            Some(operation) => (
                operation.epoch,
                operation.mode,
                operation.terminal.is_some(),
            ),
            None => return Err(ModelError::UnknownOperation(op)),
        };
        if already_terminal {
            return Err(ModelError::OperationAlreadyTerminal(op));
        }

        let gate = self
            .epochs
            .get(&epoch)
            .expect("operation epoch exists")
            .gate;
        if let Gate::Closed(reason) = gate {
            if mode == AdapterMode::Cooperative {
                let terminal = {
                    let operation = self.ops.get_mut(&op).expect("operation exists");
                    let terminal = OpTerminal::CancelledAtSafePoint {
                        reason,
                        applied: operation.applied.clone(),
                    };
                    operation.terminal = Some(terminal.clone());
                    terminal
                };
                return Ok(AdapterStep::Terminal(OpReceipt {
                    epoch,
                    op,
                    terminal,
                }));
            }
        }

        let next_step = {
            let operation = self.ops.get(&op).expect("operation exists");
            operation.script.get(operation.cursor).copied()
        };
        let step = match next_step {
            Some(step) => step,
            None => return Ok(self.finish_completed(op, epoch)),
        };

        let effect = match step {
            ScriptStep::Acquire {
                resource,
                failures_before_success,
            } => {
                let obligation = ObligationId(self.next_obligation);
                self.next_obligation += 1;
                self.obligations.insert(
                    obligation,
                    Obligation {
                        id: obligation,
                        epoch,
                        resource,
                        attempts: 0,
                        max_attempts: self.max_release_attempts,
                        failures_remaining: failures_before_success,
                        state: ObligationState::Pending,
                    },
                );
                resource.acquired_effect()
            }
            ScriptStep::Effect(label) => label,
        };

        let completed = {
            let operation = self.ops.get_mut(&op).expect("operation exists");
            operation.applied.push(effect);
            operation.cursor += 1;
            operation.cursor == operation.script.len()
        };
        self.effect_trace.push(EffectEvent { epoch, op, effect });

        if completed {
            Ok(self.finish_completed(op, epoch))
        } else {
            Ok(AdapterStep::Applied { op, effect })
        }
    }

    fn finish_completed(&mut self, op: OpId, epoch: EpochId) -> AdapterStep {
        let terminal = {
            let operation = self.ops.get_mut(&op).expect("operation exists");
            let terminal = OpTerminal::Completed {
                result: operation.result.clone(),
                applied: operation.applied.clone(),
            };
            operation.terminal = Some(terminal.clone());
            terminal
        };
        AdapterStep::Terminal(OpReceipt {
            epoch,
            op,
            terminal,
        })
    }

    /// Accepts a receipt only for the current epoch and only once, and only if
    /// it matches the operation's actual terminal output. An old-epoch late
    /// message cannot touch a newer epoch or re-deliver a result.
    fn acknowledge_receipt(&mut self, receipt: OpReceipt) -> ReceiptDecision {
        let (op_epoch, matches_terminal, already_acknowledged) = match self.ops.get(&receipt.op) {
            Some(operation) => (
                operation.epoch,
                operation.terminal.as_ref() == Some(&receipt.terminal),
                operation.acknowledged,
            ),
            None => {
                return ReceiptDecision::InvalidReceipt {
                    op: receipt.op,
                    reason: "receipt names an unknown operation",
                }
            }
        };

        if receipt.epoch != op_epoch || !matches_terminal {
            return ReceiptDecision::InvalidReceipt {
                op: receipt.op,
                reason: "receipt does not match the operation epoch or terminal output",
            };
        }
        if self.current_epoch != Some(receipt.epoch) {
            return ReceiptDecision::IgnoredStaleEpoch {
                receipt_epoch: receipt.epoch,
                current_epoch: self.current_epoch,
            };
        }
        if already_acknowledged {
            return ReceiptDecision::IgnoredDuplicate {
                epoch: receipt.epoch,
                op: receipt.op,
            };
        }

        self.ops
            .get_mut(&receipt.op)
            .expect("operation checked above")
            .acknowledged = true;
        ReceiptDecision::Accepted {
            epoch: receipt.epoch,
            op: receipt.op,
            terminal: receipt.terminal,
        }
    }

    /// Attempts one cleanup pass over every still-pending resource only after
    /// every operation in the epoch has a matching acknowledged terminal
    /// receipt. This conservative rule prevents releasing a key while a worker
    /// might still press it again. Released resources are not called again.
    fn attempt_cleanup(&mut self, epoch: EpochId) -> Result<CleanupPass, ModelError> {
        if !self.epochs.contains_key(&epoch) {
            return Err(ModelError::UnknownEpoch(epoch));
        }
        let pending_ops = self.pending_ops(epoch);
        if !pending_ops.is_empty() {
            return Err(ModelError::OperationNotAcknowledged { epoch, pending_ops });
        }

        let pending = self.pending_obligations(epoch);
        let mut pass = CleanupPass::default();
        for obligation in pending {
            match self.release_once(obligation, epoch) {
                Ok(receipt) => pass.released.push(receipt),
                Err(error) => pass.failed.push((obligation, error)),
            }
        }
        Ok(pass)
    }

    fn release_once(
        &mut self,
        obligation: ObligationId,
        epoch: EpochId,
    ) -> Result<ReleaseReceipt, ReleaseError> {
        let record = self
            .obligations
            .get_mut(&obligation)
            .expect("cleanup only chooses recorded obligations");
        if !record.is_pending() {
            return Err(ReleaseError::AlreadyReleased(obligation));
        }
        if record.attempts >= record.max_attempts {
            return Err(ReleaseError::RetryBudgetExhausted {
                obligation,
                attempts: record.attempts,
                max_attempts: record.max_attempts,
            });
        }

        record.attempts += 1;
        let attempt = record.attempts;
        if record.failures_remaining > 0 {
            record.failures_remaining -= 1;
            return Err(ReleaseError::BackendFailure {
                obligation,
                attempt,
                message: "scripted fake release failure",
            });
        }

        record.state = ObligationState::Released { attempt };
        Ok(ReleaseReceipt {
            epoch,
            obligation,
            attempt,
        })
    }

    /// Manually advances the stop episode past its deadline. This is not a
    /// timer and never changes a gate, receipt, or release attempt.
    fn expire_stop_budget(&mut self) -> Result<StopProjection, ModelError> {
        let epoch = self.current_epoch.ok_or(ModelError::NoActiveEpoch)?;
        let gate = self.epochs.get(&epoch).expect("current epoch exists").gate;
        if matches!(gate, Gate::Open) {
            return Err(ModelError::NotStopping(epoch));
        }
        self.epochs
            .get_mut(&epoch)
            .expect("current epoch exists")
            .deadline_expired = true;
        Ok(self.stop_projection())
    }

    /// Projects the visible stop state and issues a certificate only when every
    /// acknowledgement and release receipt required by the closed epoch holds.
    fn stop_projection(&self) -> StopProjection {
        let epoch = match self.current_epoch {
            Some(epoch) => epoch,
            None => return StopProjection::Idle,
        };
        let record = self.epochs.get(&epoch).expect("current epoch exists");
        let pending_ops = self.pending_ops(epoch);
        let pending_releases = self.pending_obligations(epoch);

        let reason = match record.gate {
            Gate::Open => {
                return StopProjection::Running {
                    epoch,
                    active_ops: pending_ops,
                }
            }
            Gate::Closed(reason) => reason,
        };

        if pending_ops.is_empty() && pending_releases.is_empty() {
            let acknowledged_ops = self
                .ops
                .values()
                .filter(|operation| operation.epoch == epoch && operation.acknowledged)
                .map(|operation| operation.id)
                .collect();
            let released_obligations = self
                .obligations
                .values()
                .filter(|obligation| {
                    obligation.epoch == epoch
                        && matches!(obligation.state, ObligationState::Released { .. })
                })
                .map(|obligation| obligation.id)
                .collect();
            return StopProjection::Stopped {
                certificate: QuiescenceCertificate {
                    epoch,
                    reason,
                    acknowledged_ops,
                    released_obligations,
                },
            };
        }

        if record.deadline_expired {
            let exhausted_releases = self
                .obligations
                .values()
                .filter(|obligation| {
                    obligation.epoch == epoch
                        && obligation.is_pending()
                        && obligation.attempts >= obligation.max_attempts
                })
                .map(|obligation| obligation.id)
                .collect();
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops,
                pending_releases,
                exhausted_releases,
            }
        } else {
            StopProjection::Stopping {
                epoch,
                pending_ops,
                pending_releases,
            }
        }
    }

    fn pending_ops(&self, epoch: EpochId) -> Vec<OpId> {
        self.ops
            .values()
            .filter(|operation| operation.epoch == epoch && !operation.acknowledged)
            .map(|operation| operation.id)
            .collect()
    }

    fn pending_obligations(&self, epoch: EpochId) -> Vec<ObligationId> {
        self.obligations
            .values()
            .filter(|obligation| obligation.epoch == epoch && obligation.is_pending())
            .map(|obligation| obligation.id)
            .collect()
    }

    fn obligation(&self, id: ObligationId) -> Option<&Obligation> {
        self.obligations.get(&id)
    }

    fn effect_trace(&self) -> &[EffectEvent] {
        &self.effect_trace
    }

    fn operation_count(&self) -> usize {
        self.ops.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_before_dispatch_returns_not_started_and_runs_no_action() {
        let mut model = QuiescenceModel::new(3);
        let epoch = model.open_epoch().unwrap();

        let accepted = model.request_stop(CancelReason::UserStop).unwrap();
        assert_eq!(
            accepted,
            StopAcceptance {
                epoch,
                reason: CancelReason::UserStop,
                already_requested: false,
            }
        );

        let rejected = model.register_op(
            OpResult::ProposedActions(vec!["synthetic.must_not_run"]),
            vec![ScriptStep::Effect("must not execute")],
            AdapterMode::Cooperative,
        );
        assert_eq!(
            rejected,
            Err(ModelError::NotStarted {
                epoch,
                reason: CancelReason::UserStop,
            })
        );

        assert_eq!(model.operation_count(), 0);
        assert!(model.effect_trace().is_empty());
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopped {
                certificate: QuiescenceCertificate {
                    epoch,
                    reason: CancelReason::UserStop,
                    acknowledged_ops: Vec::new(),
                    released_obligations: Vec::new(),
                },
            }
        );

        let repeated = model.request_stop(CancelReason::Shutdown).unwrap();
        assert!(repeated.already_requested);
        assert_eq!(repeated.reason, CancelReason::UserStop);
    }

    #[test]
    fn stop_during_work_waits_for_safe_point_ack_and_release() {
        let mut model = QuiescenceModel::new(3);
        let epoch = model.open_epoch().unwrap();
        let op = model
            .register_op(
                OpResult::ProposedActions(vec!["synthetic.old.target.click"]),
                vec![
                    ScriptStep::Acquire {
                        resource: ResourceKind::RequestBuffer,
                        failures_before_success: 0,
                    },
                    ScriptStep::Effect("send synthetic request"),
                ],
                AdapterMode::Cooperative,
            )
            .unwrap();

        assert_eq!(
            model.adapter_step(op),
            Ok(AdapterStep::Applied {
                op,
                effect: "retain request buffer",
            })
        );
        assert_eq!(model.effect_trace().len(), 1);

        let accepted = model
            .request_stop(CancelReason::PermissionWithdrawn)
            .unwrap();
        assert!(!accepted.already_requested);
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopping {
                epoch,
                pending_ops: vec![op],
                pending_releases: vec![ObligationId(1)],
            }
        );

        // Release is refused while the fake operation has not acknowledged a
        // terminal point: the worker could still have another effect to make.
        assert_eq!(
            model.attempt_cleanup(epoch),
            Err(ModelError::OperationNotAcknowledged {
                epoch,
                pending_ops: vec![op],
            })
        );
        assert_eq!(model.obligation(ObligationId(1)).unwrap().attempts, 0);

        // The cooperative fake observes cancellation at its next safe point
        // and does not execute the second, effect-bearing step.
        let receipt = match model.adapter_step(op).unwrap() {
            AdapterStep::Terminal(receipt) => receipt,
            other => panic!("expected terminal receipt, got {:?}", other),
        };
        assert_eq!(
            receipt.terminal,
            OpTerminal::CancelledAtSafePoint {
                reason: CancelReason::PermissionWithdrawn,
                applied: vec!["retain request buffer"],
            }
        );
        assert_eq!(model.effect_trace().len(), 1);

        // Even the adapter's terminal receipt is not yet a coordinator
        // acknowledgement.
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopping {
                epoch,
                pending_ops: vec![op],
                pending_releases: vec![ObligationId(1)],
            }
        );
        assert_eq!(
            model.acknowledge_receipt(receipt.clone()),
            ReceiptDecision::Accepted {
                epoch,
                op,
                terminal: OpTerminal::CancelledAtSafePoint {
                    reason: CancelReason::PermissionWithdrawn,
                    applied: vec!["retain request buffer"],
                },
            }
        );

        // The operation is acknowledged, but its buffer is not yet released.
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopping {
                epoch,
                pending_ops: Vec::new(),
                pending_releases: vec![ObligationId(1)],
            }
        );

        let pass = model.attempt_cleanup(epoch).unwrap();
        assert!(pass.failed.is_empty());
        assert_eq!(
            pass.released,
            vec![ReleaseReceipt {
                epoch,
                obligation: ObligationId(1),
                attempt: 1,
            }]
        );
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopped {
                certificate: QuiescenceCertificate {
                    epoch,
                    reason: CancelReason::PermissionWithdrawn,
                    acknowledged_ops: vec![op],
                    released_obligations: vec![ObligationId(1)],
                },
            }
        );
        assert_eq!(
            model.acknowledge_receipt(receipt),
            ReceiptDecision::IgnoredDuplicate { epoch, op }
        );
    }

    #[test]
    fn uncancellable_work_past_deadline_is_unconfirmed_until_late_ack_and_release() {
        let mut model = QuiescenceModel::new(3);
        let epoch = model.open_epoch().unwrap();
        let op = model
            .register_op(
                OpResult::Observation("synthetic frame result"),
                vec![
                    ScriptStep::Acquire {
                        resource: ResourceKind::CaptureBuffer,
                        failures_before_success: 0,
                    },
                    ScriptStep::Effect("capture returns synthetic frame"),
                ],
                AdapterMode::IgnoresCancel,
            )
            .unwrap();
        assert_eq!(
            model.adapter_step(op),
            Ok(AdapterStep::Applied {
                op,
                effect: "retain capture buffer",
            })
        );

        model.request_stop(CancelReason::FocusLost).unwrap();
        let projection = model.expire_stop_budget().unwrap();
        assert_eq!(
            projection,
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops: vec![op],
                pending_releases: vec![ObligationId(1)],
                exhausted_releases: Vec::new(),
            }
        );
        assert!(
            !matches!(projection, StopProjection::Stopped { .. }),
            "elapsed budget is not a quiescence receipt"
        );
        assert_eq!(model.obligation(ObligationId(1)).unwrap().attempts, 0);

        // No new epoch may start while this one has an unacknowledged op or
        // pending release; repeating stop cannot reset or bypass the block.
        let repeated = model.request_stop(CancelReason::Shutdown).unwrap();
        assert!(repeated.already_requested);
        assert!(matches!(
            model.stop_projection(),
            StopProjection::StopUnconfirmed { .. }
        ));
        assert_eq!(
            model.open_epoch(),
            Err(ModelError::PreviousEpochNotQuiescent {
                epoch,
                pending_ops: vec![op],
                pending_releases: vec![ObligationId(1)],
            })
        );

        // The already-entered fake call is manually allowed to finish. Its
        // late, matching completion receipt is real evidence and is accepted,
        // but it is still not a release receipt.
        let receipt = match model.adapter_step(op).unwrap() {
            AdapterStep::Terminal(receipt) => receipt,
            other => panic!("expected terminal receipt, got {:?}", other),
        };
        assert_eq!(
            receipt.terminal,
            OpTerminal::Completed {
                result: OpResult::Observation("synthetic frame result"),
                applied: vec!["retain capture buffer", "capture returns synthetic frame"],
            }
        );
        assert_eq!(model.effect_trace().len(), 2);
        assert_eq!(
            model.stop_projection(),
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops: vec![op],
                pending_releases: vec![ObligationId(1)],
                exhausted_releases: Vec::new(),
            }
        );

        assert_eq!(
            model.acknowledge_receipt(receipt),
            ReceiptDecision::Accepted {
                epoch,
                op,
                terminal: OpTerminal::Completed {
                    result: OpResult::Observation("synthetic frame result"),
                    applied: vec!["retain capture buffer", "capture returns synthetic frame"],
                },
            }
        );
        assert_eq!(
            model.stop_projection(),
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops: Vec::new(),
                pending_releases: vec![ObligationId(1)],
                exhausted_releases: Vec::new(),
            }
        );

        let pass = model.attempt_cleanup(epoch).unwrap();
        assert!(pass.failed.is_empty());
        assert_eq!(pass.released.len(), 1);
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopped {
                certificate: QuiescenceCertificate {
                    epoch,
                    reason: CancelReason::FocusLost,
                    acknowledged_ops: vec![op],
                    released_obligations: vec![ObligationId(1)],
                },
            }
        );
    }

    #[test]
    fn late_receipt_from_old_epoch_is_stale_and_cannot_replay_or_ack_new_work() {
        let mut model = QuiescenceModel::new(3);
        let old_epoch = model.open_epoch().unwrap();
        let old_op = model
            .register_op(
                OpResult::ProposedActions(vec!["synthetic.stale.action"]),
                vec![ScriptStep::Effect("old epoch action completed")],
                AdapterMode::Cooperative,
            )
            .unwrap();
        let old_receipt = match model.adapter_step(old_op).unwrap() {
            AdapterStep::Terminal(receipt) => receipt,
            other => panic!("expected terminal receipt, got {:?}", other),
        };
        assert_eq!(
            old_receipt.terminal,
            OpTerminal::Completed {
                result: OpResult::ProposedActions(vec!["synthetic.stale.action"]),
                applied: vec!["old epoch action completed"],
            }
        );

        model.request_stop(CancelReason::UserStop).unwrap();
        assert_eq!(
            model.acknowledge_receipt(old_receipt.clone()),
            ReceiptDecision::Accepted {
                epoch: old_epoch,
                op: old_op,
                terminal: old_receipt.terminal.clone(),
            }
        );
        assert!(matches!(
            model.stop_projection(),
            StopProjection::Stopped { .. }
        ));
        assert_eq!(
            model.acknowledge_receipt(old_receipt.clone()),
            ReceiptDecision::IgnoredDuplicate {
                epoch: old_epoch,
                op: old_op,
            }
        );

        let new_epoch = model.open_epoch().unwrap();
        assert_ne!(new_epoch, old_epoch);
        let new_op = model
            .register_op(
                OpResult::InputCompleted(vec!["new epoch action"]),
                vec![ScriptStep::Effect("new epoch action still gated")],
                AdapterMode::Cooperative,
            )
            .unwrap();
        let trace_len = model.effect_trace().len();
        let op_count = model.operation_count();

        assert_eq!(
            model.acknowledge_receipt(old_receipt),
            ReceiptDecision::IgnoredStaleEpoch {
                receipt_epoch: old_epoch,
                current_epoch: Some(new_epoch),
            }
        );
        assert_eq!(model.effect_trace().len(), trace_len);
        assert_eq!(model.operation_count(), op_count);
        assert_eq!(
            model.stop_projection(),
            StopProjection::Running {
                epoch: new_epoch,
                active_ops: vec![new_op],
            }
        );

        // The stale message proposed a synthetic action, but no operation or
        // effect exists for it; only the currently registered new op remains.
        assert_eq!(
            model.effect_trace(),
            &[EffectEvent {
                epoch: old_epoch,
                op: old_op,
                effect: "old epoch action completed",
            }]
        );
    }

    #[test]
    fn cleanup_failure_retries_only_pending_resources_and_stops_at_budget() {
        let mut model = QuiescenceModel::new(2);
        let epoch = model.open_epoch().unwrap();
        // The synthetic operation completes while leaving held resources
        // behind, so cleanup must release all of them and confirm each receipt.
        let op = model
            .register_op(
                OpResult::InputCompleted(vec!["Ctrl", "K"]),
                vec![
                    // First release fails, second succeeds.
                    ScriptStep::Acquire {
                        resource: ResourceKind::CtrlKey,
                        failures_before_success: 1,
                    },
                    // Releases first time.
                    ScriptStep::Acquire {
                        resource: ResourceKind::OverlayCue,
                        failures_before_success: 0,
                    },
                    // Never succeeds within this model's two-attempt budget.
                    ScriptStep::Acquire {
                        resource: ResourceKind::Microphone,
                        failures_before_success: 5,
                    },
                ],
                AdapterMode::Cooperative,
            )
            .unwrap();

        assert_eq!(
            model.adapter_step(op),
            Ok(AdapterStep::Applied {
                op,
                effect: "hold Ctrl",
            })
        );
        assert_eq!(
            model.adapter_step(op),
            Ok(AdapterStep::Applied {
                op,
                effect: "show overlay cue",
            })
        );
        let receipt = match model.adapter_step(op).unwrap() {
            AdapterStep::Terminal(receipt) => receipt,
            other => panic!("expected terminal receipt, got {:?}", other),
        };
        assert_eq!(
            receipt.terminal,
            OpTerminal::Completed {
                result: OpResult::InputCompleted(vec!["Ctrl", "K"]),
                applied: vec!["hold Ctrl", "show overlay cue", "open microphone capture"],
            }
        );
        model.request_stop(CancelReason::UserStop).unwrap();
        assert!(matches!(
            model.acknowledge_receipt(receipt),
            ReceiptDecision::Accepted { .. }
        ));

        // Pass one: Ctrl and microphone release fail; overlay succeeds.
        let first = model.attempt_cleanup(epoch).unwrap();
        assert_eq!(
            first.released,
            vec![ReleaseReceipt {
                epoch,
                obligation: ObligationId(2),
                attempt: 1,
            }]
        );
        assert_eq!(
            first.failed,
            vec![
                (
                    ObligationId(1),
                    ReleaseError::BackendFailure {
                        obligation: ObligationId(1),
                        attempt: 1,
                        message: "scripted fake release failure",
                    },
                ),
                (
                    ObligationId(3),
                    ReleaseError::BackendFailure {
                        obligation: ObligationId(3),
                        attempt: 1,
                        message: "scripted fake release failure",
                    },
                ),
            ]
        );
        assert_eq!(
            model.stop_projection(),
            StopProjection::Stopping {
                epoch,
                pending_ops: Vec::new(),
                pending_releases: vec![ObligationId(1), ObligationId(3)],
            }
        );

        // Pass two: only pending Ctrl and microphone are called. Ctrl succeeds;
        // microphone exhausts its second and final attempt. Overlay is untouched.
        let second = model.attempt_cleanup(epoch).unwrap();
        assert_eq!(
            second.released,
            vec![ReleaseReceipt {
                epoch,
                obligation: ObligationId(1),
                attempt: 2,
            }]
        );
        assert_eq!(
            second.failed,
            vec![(
                ObligationId(3),
                ReleaseError::BackendFailure {
                    obligation: ObligationId(3),
                    attempt: 2,
                    message: "scripted fake release failure",
                },
            )]
        );
        assert_eq!(model.obligation(ObligationId(1)).unwrap().attempts, 2);
        assert_eq!(model.obligation(ObligationId(2)).unwrap().attempts, 1);
        assert_eq!(model.obligation(ObligationId(3)).unwrap().attempts, 2);

        let projection = model.expire_stop_budget().unwrap();
        assert_eq!(
            projection,
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops: Vec::new(),
                pending_releases: vec![ObligationId(3)],
                exhausted_releases: vec![ObligationId(3)],
            }
        );

        // Pass three: even an explicit additional cleanup call cannot exceed
        // the budget or recount confirmed resources. Microphone stays pending.
        let third = model.attempt_cleanup(epoch).unwrap();
        assert!(third.released.is_empty());
        assert_eq!(
            third.failed,
            vec![(
                ObligationId(3),
                ReleaseError::RetryBudgetExhausted {
                    obligation: ObligationId(3),
                    attempts: 2,
                    max_attempts: 2,
                },
            )]
        );
        assert_eq!(model.obligation(ObligationId(1)).unwrap().attempts, 2);
        assert_eq!(model.obligation(ObligationId(2)).unwrap().attempts, 1);
        assert_eq!(model.obligation(ObligationId(3)).unwrap().attempts, 2);
        assert_eq!(
            model.stop_projection(),
            StopProjection::StopUnconfirmed {
                epoch,
                pending_ops: Vec::new(),
                pending_releases: vec![ObligationId(3)],
                exhausted_releases: vec![ObligationId(3)],
            }
        );
    }
}
