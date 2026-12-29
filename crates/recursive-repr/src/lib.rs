//! recursive-repr — POLYMATH lane 03: recursive relationship
//! representations.
//!
//! The representation layer for Amendment 4's Pattern atom: patterns
//! are micrograph compositions whose nodes may themselves be patterns,
//! addressed by content (sha256), versioned without in-place edits, and
//! exchangeable between consumers only through bounded projections in
//! which excluded sub-patterns are structurally absent.
//!
//! Modules:
//! - [`graph`] — MicroGraph: bit-packed multi-relation adjacency with
//!   Atom / Pattern / Opaque nodes.
//! - [`pattern`] — the A4.4 Pattern record and its canonical identity.
//! - [`store`] — PatternStore: content-addressed storage enforcing the
//!   insert-only-backwards reference discipline (a DAG by construction).
//! - [`matching`] — Recognition: condition-graph embedding with
//!   compositional pattern satisfaction.
//! - [`project`] — bounded projections (the sheaf view): expansion of
//!   visible patterns to a declared depth, opaque stubs for the rest.
//!
//! Zero dependencies. SHA-256 is implemented in-crate ([`sha256`]) and
//! pinned to FIPS 180-4 vectors; production would swap in the `sha2`
//! crate behind the same signature.

pub mod graph;
pub mod matching;
pub mod pattern;
pub mod project;
pub mod sha256;
pub mod store;

pub use graph::{GraphBuilder, GraphId, MicroGraph, NodeKind};
pub use matching::Matcher;
pub use pattern::{Pattern, PatternDraft, PatternId, SupportCounts};
pub use project::{ProjectError, ProjectedPattern, ProjectionSpec, Role};
pub use store::{PatternStore, StoreError};

pub mod organelle;
