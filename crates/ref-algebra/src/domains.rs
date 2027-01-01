//! Validated domain newtypes: the type-level half of the I/O contracts.
//!
//! A [`Fraction`] cannot hold 1.5; an [`Ordinal`] cannot hold 6 or 2.5; a
//! [`NonNegative`] cannot hold -3. The only way to build one is the
//! fallible constructor, which enforces the domain. Formulas convert Known
//! inputs into these at the boundary (in the input structs' constructors,
//! see `formulas.rs`); NotKnown inputs never reach them — they
//! short-circuit first, so a missing value is never validated into
//! existence.
//!
//! Arithmetic that stays inside a domain is provided as methods
//! ([`Fraction::complement`], [`Ordinal::as_f64`]); arithmetic that can
//! leave a domain goes through plain `f64` after an explicit `.get()` —
//! the escape hatch is visible at the call site.

use crate::error::AlgebraError;
use serde::{Deserialize, Deserializer, Serialize};

/// A fraction in [0,1]: exposure E, mitigation m, blend x_i, weights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Fraction(f64);

impl Fraction {
    pub fn new(value: f64, name: &str) -> Result<Fraction, AlgebraError> {
        if !value.is_finite() {
            return Err(AlgebraError::NotFinite {
                name: name.to_string(),
                value,
            });
        }
        if !(0.0..=1.0).contains(&value) {
            return Err(AlgebraError::OutOfDomain {
                name: name.to_string(),
                value,
                domain: "[0,1]".to_string(),
            });
        }
        Ok(Fraction(if value == 0.0 { 0.0 } else { value }))
    }

    pub fn get(self) -> f64 {
        self.0
    }

    /// 1 - self; stays in [0,1] by construction.
    pub fn complement(self) -> Fraction {
        Fraction(1.0 - self.0)
    }
}

/// A risk ordinal: an integer in 1..=5 (likelihood L, severity S).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Ordinal(u8);

impl Ordinal {
    pub fn new(value: f64, name: &str) -> Result<Ordinal, AlgebraError> {
        if !value.is_finite() {
            return Err(AlgebraError::NotFinite {
                name: name.to_string(),
                value,
            });
        }
        if !(1.0..=5.0).contains(&value) || value.fract() != 0.0 {
            return Err(AlgebraError::OutOfDomain {
                name: name.to_string(),
                value,
                domain: "integer 1..=5".to_string(),
            });
        }
        Ok(Ordinal(value as u8))
    }

    pub fn get(self) -> u8 {
        self.0
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.0)
    }
}

/// A non-negative number: rides, fare, costs, gains, caps.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct NonNegative(f64);

impl NonNegative {
    pub fn new(value: f64, name: &str) -> Result<NonNegative, AlgebraError> {
        if !value.is_finite() {
            return Err(AlgebraError::NotFinite {
                name: name.to_string(),
                value,
            });
        }
        if value < 0.0 {
            return Err(AlgebraError::OutOfDomain {
                name: name.to_string(),
                value,
                domain: ">= 0".to_string(),
            });
        }
        Ok(NonNegative(if value == 0.0 { 0.0 } else { value }))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

/// A blend weight in [0,1]. The sum-to-1 rule is a collection property
/// and is enforced by `TourScoreInputs::new`, not here.
pub type Weight = Fraction;

// Wave90: Deserialize goes through the validating constructors —
// a derived impl let Fraction(1.5) / Ordinal(0) / NonNegative(-1)
// exist despite the domain docs.
impl<'de> Deserialize<'de> for Fraction {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = f64::deserialize(d)?;
        Fraction::new(v, "fraction").map_err(serde::de::Error::custom)
    }
}
impl<'de> Deserialize<'de> for Ordinal {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = f64::deserialize(d)?;
        Ordinal::new(v, "ordinal").map_err(serde::de::Error::custom)
    }
}
impl<'de> Deserialize<'de> for NonNegative {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = f64::deserialize(d)?;
        NonNegative::new(v, "non_negative").map_err(serde::de::Error::custom)
    }
}
