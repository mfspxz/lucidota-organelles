//! graphapp — a CPU-first, std-only implementation of the RustGraph
//! "graph as app" dataflow substrate, built from the reconstruction
//! spec in `~/workspace/kernel-bench/RUSTGRAPH-RE.md`.
//!
//! The application *is* a graph of actors. One fixed substrate runs
//! every domain: an actor class is a typed state struct, a fixed-size
//! message type, and three hooks (`on_init` / `on_message` /
//! `on_commit`); the tick loop is Drain → Process → Emit → Commit with
//! snapshot isolation (a message emitted in tick t is processed in
//! tick t+1, never t), per-actor ring mailboxes with byte-budget
//! accounting, an HLC whose physical component is the tick index
//! under the barrier (spec §8; full per-message stamps are an API
//! variant, not the shipped path), and a hash-chained per-tick
//! journal; re-executing a run must reproduce its journal
//! digest-for-digest, and a caller-pinned anchor detects truncation
//! or recomputed rewrites.
//!
//! # Reference-implementation doctrine
//!
//! This CPU build is the reference implementation. Observable
//! semantics live in exactly one place — [`backend::process_range`]
//! plus the engine's delivery and journal code — and every backend
//! (today: sequential and parallel-CPU; tomorrow: CUDA) executes
//! through the [`backend::Backend`] seam, which controls only
//! partitioning and scheduling. Future backends are verified
//! differentially against this one: identical inputs must produce
//! identical journal hash sequences.
//!
//! Determinism is the correctness property: identical inputs produce
//! identical journals at any worker-thread count. Delivery order is
//! canonical (sender-index, then emission order); there is no atomics
//! contention, no work stealing, and no float-order nondeterminism on
//! the semantic path.
//!
//! Epistemic note: the original system's published performance
//! numbers are UNVERIFIED (they come from proprietary code and
//! single-pass PoC kernels; see spec §11/§14). This crate claims
//! semantic equivalence to the spec, measured honestly on CPU —
//! nothing about the original's rates.

pub mod backend;
pub mod classes;
pub mod engine;
pub mod hlc;
pub mod journal;
pub mod merge;
#[cfg(feature = "governed")]
pub mod organelle;
pub mod selfcorrect;
pub mod sha256;
pub mod util;

pub use backend::{Backend, ParallelBackend, SequentialBackend};
pub use engine::{ActorClass, Engine, Env, Mailbox, MailboxHeader, Outbox};
pub use hlc::Hlc;
pub use journal::{verify_against_anchor, verify_chain, AnchorError, JournalAnchor, JournalRecord};
#[cfg(feature = "governed")]
pub use merge::kernel_export;
pub use merge::{
    application_message, Conflict, CyclePolicy, DecisionRecord, EvidenceClass, EvidenceRef,
    Governor, GovernorPolicy, Grant, GrantScope, GraphSnapshot, LoserDisposition, MergeEvent,
    MergeJournal, MergeKind, MergeProposal, NodeSnapshot, PermissionClass, PreferenceKey,
    ProposalPayload, PropositionContext, Verdict, HOST_PROPOSER,
};
pub use selfcorrect::{CorrectionReport, ScGraph, ScMsg, ScState, SelfCorrect};
