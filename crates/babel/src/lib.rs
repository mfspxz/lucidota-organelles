//! BABEL — deterministic metamorphic representation testing engine (std-only).
//! Usable both as the standalone `babel` CLI and as an embedded library crate.


/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;
pub mod checker;
pub mod graph;
pub mod rng;
pub mod runner;
pub mod sha256;
pub mod subjects;
pub mod transforms;
