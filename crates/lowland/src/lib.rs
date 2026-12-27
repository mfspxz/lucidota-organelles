//! Lowland — the enforcement layer. Validated research, compiled into
//! deterministic, typed, lightweight functions that are invoked
//! automatically at every applicable boundary. No LLM decides whether
//! validation is necessary. No bypass paths. Fail closed, preserve
//! evidence, emit receipts (the caller receipts; these functions only
//! return verdicts and never mutate what they inspect).
//!
//! Canonical forms for new composition. The proven in-place
//! implementations (ORL1 receipt log, dispatch-fabric effect log,
//! ledger.py, proof-ledger, wreck-worker) are NOT replaced by this
//! crate; migration is a later, separate step.


/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;
pub mod claim;
pub mod json;
pub mod key;
pub mod record;
pub mod recovery;
pub mod tail;

pub use claim::{validate_claim, ClaimArtifact, ClaimReason, ClaimReport, Evidence};
pub use key::{decode_key, KeyError, KeyInput};
pub use record::{strict_parse_record, validate_record, RecordError};
pub use recovery::{righting_time_index, score_recovery_priority, ScoreError};
pub use tail::{validate_tail, TailVerdict};
