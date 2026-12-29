//! Kleene strong three-valued (ternary) epistemic logic.
//!
//! Foundational invariant across all 4 layers: every claim, verification check,
//! and ontology evaluation resolves to `Proven`, `Disproven`, or `Unknown` —
//! never collapsing absence of evidence into false certainty.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Three-valued epistemic verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TernaryVerdict {
    /// Independently verified by deterministic execution or cryptographic proof.
    Proven,
    /// Independently falsified by counterexample, mismatch, or failed invariant.
    Disproven,
    /// Unverified, missing boundary access, or insufficient evidence (fail-closed).
    Unknown,
}

impl TernaryVerdict {
    /// Kleene strong conjunction (`Proven` iff both `Proven`; `Disproven` if either `Disproven`; else `Unknown`).
    pub const fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Disproven, _) | (_, Self::Disproven) => Self::Disproven,
            (Self::Proven, Self::Proven) => Self::Proven,
            _ => Self::Unknown,
        }
    }

    /// Kleene strong disjunction (`Proven` if either `Proven`; `Disproven` iff both `Disproven`; else `Unknown`).
    pub const fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Proven, _) | (_, Self::Proven) => Self::Proven,
            (Self::Disproven, Self::Disproven) => Self::Disproven,
            _ => Self::Unknown,
        }
    }

    /// Kleene strong negation (`Unknown` remains `Unknown`).
    pub const fn not(self) -> Self {
        match self {
            Self::Proven => Self::Disproven,
            Self::Disproven => Self::Proven,
            Self::Unknown => Self::Unknown,
        }
    }

    /// Fail-closed gate helper: returns `true` ONLY for `Proven`.
    pub const fn is_proven(self) -> bool {
        matches!(self, Self::Proven)
    }
}

impl fmt::Display for TernaryVerdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Proven => f.write_str("PROVEN"),
            Self::Disproven => f.write_str("DISPROVEN"),
            Self::Unknown => f.write_str("UNKNOWN"),
        }
    }
}
