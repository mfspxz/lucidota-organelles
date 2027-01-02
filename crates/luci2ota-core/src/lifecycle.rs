//! Universal Evidence Lifecycle State Machine ("Never Define Done Again").
//!
//! Every sealed `EvidenceBox` has an explicit lifecycle state:
//! - `Unassigned`: freshly captured into CAS + Event Log, awaiting routing.
//! - `WorkflowBuilding`: novel pattern detected; a new workflow is being created.
//! - `InFlight`: assigned to one concrete workflow execution.
//! - `Done`: the workflow's verification obligations were discharged at
//!   the gate (terminal, verified success).
//! - `ConcludedUnverified`: the workflow ran to the end but its
//!   verification obligation was NOT satisfied (terminal, honest
//!   non-success). Execution completion and verified success are
//!   different states and are never conflated.
//! - `Superseded`: explicitly replaced by a newer evidence/workflow decision (terminal).
//!
//! INTEGRATION WAVE 1 (Lane D reduction + formal-model finding F-4):
//! `Done` is reachable ONLY through [`crate::gate::Gate::complete`]. The
//! `Done` variant carries a [`crate::gate::DoneProof`] whose only
//! constructor is the gate, and there is deliberately NO `CompleteWorkflow`
//! event: [`LifecycleState::transition`] is a pure bookkeeping machine
//! for assignment/conclusion/supersession and cannot produce `Done` at
//! all. A persisted `Done` without its proof does not deserialize, and a
//! reloaded `Done` is believed only after
//! [`crate::gate::Gate::verify_done`] re-verifies every receipt
//! signature against the pinned registry.
//!
//! The receipt type that used to live here (`VerificationReceipt`, an
//! unauthenticated-by-default struct any caller could mint) is deleted;
//! the single receipt type is now [`crate::gate::SealedReceipt`].

use crate::gate::DoneProof;
use crate::identity::is_canonical_id;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Strict lifecycle state of an `EvidenceBox`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LifecycleState {
    Unassigned,
    WorkflowBuilding {
        draft_workflow_id: String,
    },
    InFlight {
        workflow_id: String,
        /// Identity of this one execution; the gate binds completion
        /// receipts to it, so a receipt minted for another execution —
        /// or replayed into a different instance — does not bind.
        execution_id: String,
    },
    Done {
        workflow_id: String,
        completion_note: String,
        /// The gate's proof of completion. Its only constructor is
        /// `Gate::complete`; see the module docs.
        proof: DoneProof,
    },
    /// The execution ran to the end WITHOUT its verification obligation
    /// being satisfied. Terminal and honest: this is not `Done`.
    ConcludedUnverified {
        workflow_id: String,
        note: String,
    },
    Superseded {
        by_workflow_id: String,
    },
}

/// Events that advance an `EvidenceBox` through its lifecycle. There is
/// intentionally no completion event — see the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum LifecycleEvent {
    StartWorkflowDesign {
        draft_workflow_id: String,
    },
    AssignWorkflow {
        workflow_id: String,
        execution_id: String,
    },
    /// End the execution without verified success (e.g., a model answered
    /// but nothing verified the answer). Lands in `ConcludedUnverified`.
    ConcludeUnverified {
        workflow_id: String,
        note: String,
    },
    Supersede {
        by_workflow_id: String,
    },
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LifecycleError {
    #[error("cannot transition from terminal state `{0:?}`")]
    TerminalState(LifecycleState),
    #[error("cannot transition workflow `{attempted}` while in state `{current:?}`")]
    WorkflowMismatch {
        current: LifecycleState,
        attempted: String,
    },
    #[error("empty workflow identifier is forbidden")]
    EmptyWorkflowId,
    #[error("empty execution identifier is forbidden")]
    EmptyExecutionId,
    #[error("empty completion note is forbidden")]
    EmptyCompletionNote,
}

impl LifecycleState {
    /// Returns true once the item has been handled: a workflow is being
    /// built or is running, the item reached a terminal conclusion
    /// (`Done`, `ConcludedUnverified`, or `Superseded`). Note this is an
    /// accounting check, NOT a success check — `ConcludedUnverified`
    /// counts as accounted for while explicitly not being verified-done.
    pub fn is_accounted_for(&self) -> bool {
        matches!(
            self,
            Self::WorkflowBuilding { .. }
                | Self::InFlight { .. }
                | Self::Done { .. }
                | Self::ConcludedUnverified { .. }
                | Self::Superseded { .. }
        )
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Done { .. } | Self::ConcludedUnverified { .. } | Self::Superseded { .. }
        )
    }

    /// True only for verified success. `ConcludedUnverified` is terminal
    /// but is NOT done. The `Done` variant can only be constructed with
    /// a gate-minted [`DoneProof`], so matching it is meaningful.
    pub fn is_verified_done(&self) -> bool {
        matches!(self, Self::Done { .. })
    }

    /// Apply a deterministic bookkeeping transition. This machine
    /// cannot produce `Done` — completion lives exclusively in
    /// [`crate::gate::Gate::complete`].
    pub fn transition(self, event: LifecycleEvent) -> Result<Self, LifecycleError> {
        match (self, event) {
            (
                s
                @ (Self::Done { .. } | Self::ConcludedUnverified { .. } | Self::Superseded { .. }),
                _,
            ) => Err(LifecycleError::TerminalState(s)),
            (Self::Unassigned, LifecycleEvent::StartWorkflowDesign { draft_workflow_id }) => {
                // Wave164: padded/invisible ids are lookalike identities.
                if !is_canonical_id(&draft_workflow_id) {
                    return Err(LifecycleError::EmptyWorkflowId);
                }
                Ok(Self::WorkflowBuilding { draft_workflow_id })
            }
            (
                Self::Unassigned | Self::WorkflowBuilding { .. },
                LifecycleEvent::AssignWorkflow {
                    workflow_id,
                    execution_id,
                },
            ) => {
                if !is_canonical_id(&workflow_id) {
                    return Err(LifecycleError::EmptyWorkflowId);
                }
                if !is_canonical_id(&execution_id) {
                    return Err(LifecycleError::EmptyExecutionId);
                }
                Ok(Self::InFlight {
                    workflow_id,
                    execution_id,
                })
            }
            (
                Self::InFlight {
                    workflow_id: active,
                    execution_id: active_execution,
                },
                LifecycleEvent::ConcludeUnverified { workflow_id, note },
            ) => {
                if workflow_id != active {
                    return Err(LifecycleError::WorkflowMismatch {
                        current: Self::InFlight {
                            workflow_id: active,
                            execution_id: active_execution,
                        },
                        attempted: workflow_id,
                    });
                }
                if note.trim().is_empty() {
                    return Err(LifecycleError::EmptyCompletionNote);
                }
                Ok(Self::ConcludedUnverified { workflow_id, note })
            }
            (current, LifecycleEvent::ConcludeUnverified { workflow_id, .. }) => {
                Err(LifecycleError::WorkflowMismatch {
                    current,
                    attempted: workflow_id,
                })
            }
            (_, LifecycleEvent::Supersede { by_workflow_id }) => {
                if !is_canonical_id(&by_workflow_id) {
                    return Err(LifecycleError::EmptyWorkflowId);
                }
                Ok(Self::Superseded { by_workflow_id })
            }
            (
                current @ Self::WorkflowBuilding { .. },
                LifecycleEvent::StartWorkflowDesign { .. },
            )
            | (current @ Self::InFlight { .. }, LifecycleEvent::StartWorkflowDesign { .. })
            | (current @ Self::InFlight { .. }, LifecycleEvent::AssignWorkflow { .. }) => {
                Err(LifecycleError::WorkflowMismatch {
                    current,
                    attempted: "re-entry".into(),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assign() -> LifecycleState {
        LifecycleState::Unassigned
            .transition(LifecycleEvent::AssignWorkflow {
                workflow_id: "wf".into(),
                execution_id: "exec-1".into(),
            })
            .unwrap()
    }

    #[test]
    fn assignment_and_unverified_conclusion_are_bookkeeping() {
        let in_flight = assign();
        assert!(matches!(in_flight, LifecycleState::InFlight { .. }));
        let concluded = in_flight
            .transition(LifecycleEvent::ConcludeUnverified {
                workflow_id: "wf".into(),
                note: "model answered; nothing verified it".into(),
            })
            .unwrap();
        assert!(matches!(
            concluded,
            LifecycleState::ConcludedUnverified { .. }
        ));
        assert!(!concluded.is_verified_done());
        assert!(concluded.is_accounted_for());
        assert!(concluded.is_terminal());
    }

    #[test]
    fn terminal_states_reject_further_transitions() {
        let concluded = assign()
            .transition(LifecycleEvent::ConcludeUnverified {
                workflow_id: "wf".into(),
                note: "done-ish".into(),
            })
            .unwrap();
        let err = concluded
            .transition(LifecycleEvent::Supersede {
                by_workflow_id: "wf-2".into(),
            })
            .unwrap_err();
        assert!(matches!(err, LifecycleError::TerminalState(_)));
    }

    #[test]
    fn mismatched_conclusion_is_rejected() {
        let err = assign()
            .transition(LifecycleEvent::ConcludeUnverified {
                workflow_id: "other-wf".into(),
                note: "wrong workflow".into(),
            })
            .unwrap_err();
        assert!(matches!(err, LifecycleError::WorkflowMismatch { .. }));
    }

    #[test]
    fn empty_identifiers_fail_closed() {
        assert_eq!(
            LifecycleState::Unassigned.transition(LifecycleEvent::AssignWorkflow {
                workflow_id: String::new(),
                execution_id: "exec-1".into(),
            }),
            Err(LifecycleError::EmptyWorkflowId)
        );
        assert_eq!(
            LifecycleState::Unassigned.transition(LifecycleEvent::AssignWorkflow {
                workflow_id: "wf".into(),
                execution_id: String::new(),
            }),
            Err(LifecycleError::EmptyExecutionId)
        );
    }
}
