//! Typed errors for the algebra engine.
//!
//! W3 returned `Result<_, String>`; a string error cannot be matched on,
//! so callers could not distinguish "input out of domain" (a data error —
//! refuse) from "weights don't sum" (a contract error — refuse) from a
//! missing input. W6 errors are typed: every failure mode is a variant,
//! and the variants are part of the I/O contract.
//!
//! Note what is NOT an error: a NotKnown input. Missing data is a value
//! (`Val::NotKnown`), never an error — it propagates through the formula
//! and lands in the output. Errors are reserved for inputs that are
//! present and wrong.

use std::fmt;

/// Every way a formula's input contract can be violated.
#[derive(Debug, Clone, PartialEq)]
pub enum AlgebraError {
    /// A Known value lies outside its stated domain (e.g. L=7, E=1.5,
    /// a negative cost, a non-integer ordinal).
    OutOfDomain {
        name: String,
        value: f64,
        domain: String,
    },
    /// A Known value is NaN or infinite. Non-finite numbers are not
    /// numbers; computing on them would manufacture a result.
    NotFinite { name: String, value: f64 },
    /// A blend was supplied with no terms at all.
    EmptyTerms,
    /// Blend weights do not sum to 1 (tolerance 1e-9).
    WeightsDoNotSum { sum: f64 },
    /// The accumulation's stock unit label is empty. A stock without a
    /// stated unit is a bare number — refused.
    EmptyUnit,
}

impl fmt::Display for AlgebraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AlgebraError::OutOfDomain {
                name,
                value,
                domain,
            } => write!(f, "input '{name}' = {value}, outside domain {domain}"),
            AlgebraError::NotFinite { name, value } => {
                write!(f, "input '{name}' = {value}, not a finite number")
            }
            AlgebraError::EmptyTerms => write!(f, "no blend terms supplied"),
            AlgebraError::WeightsDoNotSum { sum } => {
                write!(f, "weights sum to {sum}, must sum to 1")
            }
            AlgebraError::EmptyUnit => {
                write!(f, "accumulation stock unit must not be empty")
            }
        }
    }
}

impl std::error::Error for AlgebraError {}
