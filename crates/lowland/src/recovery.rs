//! `score_recovery_priority` — Serpentina's recovered self-righting
//! morphology primitive (full source recovered; DIG-ELASTIC-RATMAZE
//! §3.1). Biology origin: shell shape and body mass influence flip
//! time. Estate use, in the recovered docstring's words: "recovery
//! scoring for toppled workflows: long/flat/high-mass states need
//! stronger assistance; compact/spherical states self-recover
//! faster." The module only *scores* — retry/dead-letter behaviour
//! belongs to the consuming scheduler.
//!
//! Recovered exactly:
//!   righting_time_index = mass^(1/3) * exp(0.35 * flatness) / neck_lever
//! and `recovery_priority` = that index "normalised to 0..1" as a
//! scheduler rescue/rollback assistance score.
//!
//! NOT pinned in the recovered text: the exact normalization. The
//! dig records only that the index is normalised to 0..1; no formula
//! for the normalization (nor for the source's `sphericity_index` /
//! `flatness_index` helpers) survives in the recovered material.
//! The normalization below is therefore OUR choice, flagged as such:
//! priority = index / (1 + index), the parameter-free monotonic map
//! [0, inf) -> [0, 1). It preserves the recovered ordering — a state
//! that is harder to right (higher index) always scores higher
//! (needs stronger assistance) — and needs no calibration constants.
//!
//! Invocation boundary: the scheduler's rescue/rollback decision for
//! a toppled/stalled workflow state. Inputs are the state's measured
//! morphology (mass, flatness, neck_lever); invalid measurements
//! fail closed — an unscored state gets no automatic rescue priority
//! from this function.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScoreError {
    /// An input was NaN or infinite — not a measurement.
    NonFinite { field: &'static str },
    /// Mass must be >= 0.
    NegativeMass,
    /// Neck lever must be > 0 (it divides).
    NonPositiveNeckLever,
}

fn check(mass: f64, flatness: f64, neck_lever: f64) -> Result<(), ScoreError> {
    if !mass.is_finite() {
        return Err(ScoreError::NonFinite { field: "mass" });
    }
    if !flatness.is_finite() {
        return Err(ScoreError::NonFinite { field: "flatness" });
    }
    if !neck_lever.is_finite() {
        return Err(ScoreError::NonFinite {
            field: "neck_lever",
        });
    }
    if mass < 0.0 {
        return Err(ScoreError::NegativeMass);
    }
    if neck_lever <= 0.0 {
        return Err(ScoreError::NonPositiveNeckLever);
    }
    Ok(())
}

/// The recovered index, unnormalised:
/// `mass^(1/3) * exp(0.35 * flatness) / neck_lever`.
pub fn righting_time_index(mass: f64, flatness: f64, neck_lever: f64) -> Result<f64, ScoreError> {
    check(mass, flatness, neck_lever)?;
    Ok(mass.cbrt() * (0.35 * flatness).exp() / neck_lever)
}

/// The 0..1 recovery-priority score. The index is recovered; the
/// normalization `index / (1 + index)` is OUR choice (see module
/// docs) — monotonic in the index, parameter-free, bounded in
/// [0, 1).
pub fn score_recovery_priority(
    mass: f64,
    flatness: f64,
    neck_lever: f64,
) -> Result<f64, ScoreError> {
    let index = righting_time_index(mass, flatness, neck_lever)?;
    if index.is_infinite() {
        // exp overflow on an extreme flatness: the state is as hard
        // to right as the score can express.
        return Ok(1.0);
    }
    Ok(index / (1.0 + index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    // The recovered formula, evaluated at its anchor points.
    #[test]
    fn index_matches_recovered_formula() {
        // mass 1, flatness 0, lever 1 -> 1 * e^0 / 1 = 1
        assert!(approx(righting_time_index(1.0, 0.0, 1.0).unwrap(), 1.0));
        // mass 8 -> cube root 2
        assert!(approx(righting_time_index(8.0, 0.0, 1.0).unwrap(), 2.0));
        // lever divides
        assert!(approx(righting_time_index(8.0, 0.0, 2.0).unwrap(), 1.0));
        // flatness enters as exp(0.35 * flatness)
        assert!(approx(
            righting_time_index(1.0, 1.0, 1.0).unwrap(),
            (0.35f64).exp()
        ));
        // zero mass -> zero index (nothing to right)
        assert!(approx(righting_time_index(0.0, 3.0, 1.0).unwrap(), 0.0));
    }

    #[test]
    fn priority_is_bounded_and_monotonic_in_the_index() {
        assert!(approx(score_recovery_priority(1.0, 0.0, 1.0).unwrap(), 0.5));
        assert!(approx(score_recovery_priority(0.0, 0.0, 1.0).unwrap(), 0.0));
        // Recovered ordering: long/flat/high-mass needs stronger
        // assistance than compact states.
        let hard = score_recovery_priority(1000.0, 4.0, 0.5).unwrap();
        let easy = score_recovery_priority(1.0, 0.0, 2.0).unwrap();
        assert!(hard > easy);
        assert!((0.0..1.0).contains(&hard));
        // Monotonic in each factor per the formula's shape.
        let base = score_recovery_priority(10.0, 1.0, 1.0).unwrap();
        assert!(score_recovery_priority(20.0, 1.0, 1.0).unwrap() > base);
        assert!(score_recovery_priority(10.0, 2.0, 1.0).unwrap() > base);
        assert!(score_recovery_priority(10.0, 1.0, 2.0).unwrap() < base);
    }

    #[test]
    fn invalid_measurements_fail_closed() {
        assert_eq!(
            score_recovery_priority(-1.0, 0.0, 1.0),
            Err(ScoreError::NegativeMass)
        );
        assert_eq!(
            score_recovery_priority(1.0, 0.0, 0.0),
            Err(ScoreError::NonPositiveNeckLever)
        );
        assert_eq!(
            score_recovery_priority(1.0, 0.0, -2.0),
            Err(ScoreError::NonPositiveNeckLever)
        );
        assert_eq!(
            score_recovery_priority(f64::NAN, 0.0, 1.0),
            Err(ScoreError::NonFinite { field: "mass" })
        );
        assert_eq!(
            score_recovery_priority(1.0, f64::INFINITY, 1.0),
            Err(ScoreError::NonFinite { field: "flatness" })
        );
    }
}
