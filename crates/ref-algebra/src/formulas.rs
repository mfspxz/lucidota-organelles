//! The four formulas from algebra-primitives.json, implemented exactly as
//! specified — with typed I/O contracts (W6).
//!
//! W3 took inputs as `&[Input]` with string name lookup and returned
//! `Result<Computation, String>`. W6 replaces that with:
//!
//! - **Typed input structs** ([`BaseViabilityInputs`], [`TourScoreInputs`],
//!   [`RiskInputs`], [`AccumulationInputs`]): named fields, no string
//!   lookup, no missing-input error possible — you cannot call a formula
//!   without supplying every input slot.
//! - **Validating constructors**: the input structs' `new` functions
//!   validate every Known value into a domain newtype ([`Fraction`],
//!   [`Ordinal`], [`NonNegative`]) and return a typed
//!   [`AlgebraError`] on violation. NotKnown inputs skip validation —
//!   there is nothing to validate — and flow through the formula.
//! - **Typed outputs** ([`BaseViabilityOutput`], [`TourScoreOutput`],
//!   [`RiskOutput`], [`AccumulationOutput`]): derived values that were
//!   strings in W3 are enums now — [`RiskBand`], [`CapCheck`] — so a
//!   consumer matches on them instead of parsing a note.
//! - **Infallible formulas**: once the inputs are constructed, the
//!   computation cannot fail. The `Result` is gone from the formula
//!   signatures because the contract is enforced at construction.
//!
//! The [`Computation`] envelope (full input provenance + stable sha256
//! id) is unchanged from W3 and is returned alongside the typed output
//! in [`FormulaResult`].
//!
//! Validation vs unknown, kept distinct (W3 rule, unchanged):
//! - A value that is NotKnown propagates as NotKnown (the algebra rule).
//! - A value that is Known but outside its domain is an `Err` at
//!   construction — the computation is refused, not computed. An invalid
//!   number is not "unknown", it is wrong.

use crate::domains::{Fraction, NonNegative, Ordinal, Weight};
use crate::error::AlgebraError;
use crate::value::{Computation, Derived, Input, Provenance, State, Val};

pub const FORMULA_VERSION: &str = "algebra-primitives-v1";

fn base(formula: &str, form: &str, applies_to: &str, scenario: &str) -> Computation {
    Computation {
        formula: formula.to_string(),
        formula_version: FORMULA_VERSION.to_string(),
        form: form.to_string(),
        applies_to: applies_to.to_string(),
        scenario: scenario.to_string(),
        inputs: vec![],
        output: Val::unknown("not computed"),
        derived: vec![],
        id: String::new(),
    }
}

/// The result of a formula: the typed output plus the provenance
/// envelope. The typed output is what consumers compute on; the
/// computation is the receipt (inputs + stable id).
#[derive(Debug, Clone)]
pub struct FormulaResult<O> {
    pub output: O,
    pub computation: Computation,
}

/// Validate a Known value against a domain newtype; NotKnown passes
/// through untouched (there is nothing to validate).
fn check_non_negative(input: &Input) -> Result<(), AlgebraError> {
    if let Some(x) = input.val.value() {
        NonNegative::new(x, &input.name)?;
    }
    Ok(())
}

fn check_fraction(input: &Input) -> Result<(), AlgebraError> {
    if let Some(x) = input.val.value() {
        Fraction::new(x, &input.name)?;
    }
    Ok(())
}

fn check_ordinal(input: &Input) -> Result<(), AlgebraError> {
    if let Some(x) = input.val.value() {
        Ordinal::new(x, &input.name)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BaseViability
// ---------------------------------------------------------------------------

/// Typed inputs for BaseViability. All six slots are required by
/// construction — there is no "missing input" failure mode left.
#[derive(Debug, Clone)]
pub struct BaseViabilityInputs {
    pub rides: Input,
    pub fare: Input,
    pub rent_day: Input,
    pub licence_day: Input,
    pub labour_day: Input,
    pub energy_day: Input,
}

impl BaseViabilityInputs {
    /// Validate: every Known value must be finite and >= 0.
    pub fn new(
        rides: Input,
        fare: Input,
        rent_day: Input,
        licence_day: Input,
        labour_day: Input,
        energy_day: Input,
    ) -> Result<BaseViabilityInputs, AlgebraError> {
        for i in [
            &rides,
            &fare,
            &rent_day,
            &licence_day,
            &labour_day,
            &energy_day,
        ] {
            check_non_negative(i)?;
        }
        Ok(BaseViabilityInputs {
            rides,
            fare,
            rent_day,
            licence_day,
            labour_day,
            energy_day,
        })
    }
}

#[derive(Debug, Clone)]
pub struct BaseViabilityOutput {
    /// V_day = (rides * fare) - costs. NotKnown if any input is NotKnown.
    pub v_day: Val,
    /// Symbolic break-even. Always NotKnown(Unknown): the six inputs do
    /// not split costs into fixed_day / variable_per_ride.
    pub rides_break_even: Val,
}

/// BaseViability: V_day = (rides * fare) - (rent_day + licence_day +
/// labour_day + energy_day). Infallible: the inputs were validated at
/// construction.
pub fn base_viability(
    inputs: &BaseViabilityInputs,
    scenario: &str,
) -> FormulaResult<BaseViabilityOutput> {
    let revenue = inputs.rides.val.mul(&inputs.fare.val, "CAD/day");
    let costs = inputs
        .rent_day
        .val
        .add(&inputs.licence_day.val, "CAD/day")
        .add(&inputs.labour_day.val, "CAD/day")
        .add(&inputs.energy_day.val, "CAD/day");
    let mut v_day = revenue.sub(&costs, "CAD/day");
    // Wave90: intermediate overflow (revenue or costs beyond f64)
    // must not lose a finite difference. Recompute with exact
    // power-of-two scaling only when the direct path overflowed;
    // ordinary values keep their exact direct result.
    if v_day.value().is_none() {
        let vals = [
            inputs.rides.val.value(),
            inputs.fare.val.value(),
            inputs.rent_day.val.value(),
            inputs.licence_day.val.value(),
            inputs.labour_day.val.value(),
            inputs.energy_day.val.value(),
        ];
        if let [Some(rides), Some(fare), Some(rent), Some(lic), Some(lab), Some(energy)] = vals {
            let cost_max = rent.max(lic).max(lab).max(energy);
            let rev_log = if rides > 0.0 && fare > 0.0 {
                rides.log2() + fare.log2()
            } else {
                f64::NEG_INFINITY
            };
            let cost_log = if cost_max > 0.0 {
                cost_max.log2() + 2.0
            } else {
                f64::NEG_INFINITY
            };
            let k = rev_log.max(cost_log).floor().clamp(-1000.0, 1023.0);
            if k.is_finite() {
                let half = (k / 2.0).floor();
                let rev_scaled = (rides / half.exp2()) * (fare / (k - half).exp2());
                let costs_scaled = (rent + lic + lab + energy) / k.exp2();
                // Sum of scaled costs separately when the raw sum overflowed.
                let costs_scaled = if costs_scaled.is_finite() {
                    costs_scaled
                } else {
                    rent / k.exp2() + lic / k.exp2() + lab / k.exp2() + energy / k.exp2()
                };
                let v = (rev_scaled - costs_scaled) * k.exp2();
                if v.is_finite() {
                    v_day = Val::known(v, "CAD/day");
                }
            }
        }
    }
    let break_even = Val::unknown(
        "symbolic only: rides_break_even = fixed_day / (fare - variable_per_ride); \
         the inputs do not split costs into fixed_day / variable_per_ride",
    );
    let mut c = base(
        "BaseViability",
        "V_day = (rides * fare) - (rent_day + licence_day + labour_day + energy_day)",
        "cute_city_base",
        scenario,
    );
    c.inputs = vec![
        inputs.rides.clone(),
        inputs.fare.clone(),
        inputs.rent_day.clone(),
        inputs.licence_day.clone(),
        inputs.labour_day.clone(),
        inputs.energy_day.clone(),
    ];
    c.output = v_day.clone();
    c.derived = vec![Derived {
        name: "rides_break_even".to_string(),
        val: break_even.clone(),
        note: "Symbolic break-even from the definition file. Not computable \
               from the six inputs as specified; needs a fixed/variable split."
            .to_string(),
    }];
    FormulaResult {
        output: BaseViabilityOutput {
            v_day,
            rides_break_even: break_even,
        },
        computation: c.finalise(),
    }
}

// ---------------------------------------------------------------------------
// TourScore_blend
// ---------------------------------------------------------------------------

/// One blend term: a decision weight plus a data input. The weight is a
/// validated [`Weight`] — a term with an out-of-domain weight cannot be
/// constructed.
#[derive(Debug, Clone)]
pub struct TourTerm {
    pub name: String,
    pub weight: Weight,
    pub weight_provenance: Provenance,
    pub x: Input,
}

/// Typed inputs for TourScore_blend: a non-empty list of terms whose
/// weights sum to 1. The sum rule is enforced by the constructor.
#[derive(Debug, Clone)]
pub struct TourScoreInputs {
    pub terms: Vec<TourTerm>,
}

impl TourScoreInputs {
    pub fn new(terms: Vec<TourTerm>) -> Result<TourScoreInputs, AlgebraError> {
        if terms.is_empty() {
            return Err(AlgebraError::EmptyTerms);
        }
        let wsum: f64 = terms.iter().map(|t| t.weight.get()).sum();
        if (wsum - 1.0).abs() > 1e-9 {
            return Err(AlgebraError::WeightsDoNotSum { sum: wsum });
        }
        for t in &terms {
            check_fraction(&t.x)?;
        }
        Ok(TourScoreInputs { terms })
    }
}

#[derive(Debug, Clone)]
pub struct TourScoreOutput {
    /// Score in [0,1]. NotKnown if any x is NotKnown — including a
    /// zero-weighted term: 0 * NotKnown = NotKnown.
    pub score: Val,
}

/// TourScore_blend: Score = sum_i(w_i * x_i). Infallible: weights and x
/// domains were validated at construction.
pub fn tour_score(inputs: &TourScoreInputs, scenario: &str) -> FormulaResult<TourScoreOutput> {
    let mut score = Val::known(0.0, "score [0,1]");
    let mut c_inputs: Vec<Input> = Vec::new();
    for t in &inputs.terms {
        c_inputs.push(Input {
            name: format!("w_{}", t.name),
            val: Val::known(t.weight.get(), "weight"),
            provenance: t.weight_provenance.clone(),
        });
        c_inputs.push(t.x.clone());
        score = score.add(&t.x.val.scale(t.weight.get(), "score [0,1]"), "score [0,1]");
    }
    let mut c = base(
        "TourScore_blend",
        "Score = sum_i( w_i * x_i ), sum_i(w_i) = 1, x_i in [0,1], Score in [0,1]",
        "cute_city_tour",
        scenario,
    );
    c.inputs = c_inputs;
    c.output = score.clone();
    FormulaResult {
        output: TourScoreOutput { score },
        computation: c.finalise(),
    }
}

// ---------------------------------------------------------------------------
// Risk
// ---------------------------------------------------------------------------

/// The risk band: a typed category, not a string to parse. `Unknown`
/// means R is NotKnown — a threshold cannot be applied to an unknown
/// value, so no band is claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskBand {
    Accept,
    Mitigate,
    Stop,
    Unknown,
}

/// Risk thresholds (a decision, not a law of nature — labelled as such).
#[derive(Debug, Clone)]
pub struct RiskThresholds {
    /// R >= stop_at means stop.
    pub stop_at: f64,
    /// stop_at > R >= mitigate_at means mitigate; below means accept.
    pub mitigate_at: f64,
    pub provenance: Provenance,
}

impl RiskThresholds {
    /// Validated constructor: stop_at > mitigate_at >= 0, both finite.
    pub fn new(
        stop_at: f64,
        mitigate_at: f64,
        provenance: Provenance,
    ) -> Result<RiskThresholds, AlgebraError> {
        if !stop_at.is_finite() {
            return Err(AlgebraError::NotFinite {
                name: "stop_at".to_string(),
                value: stop_at,
            });
        }
        if !mitigate_at.is_finite() {
            return Err(AlgebraError::NotFinite {
                name: "mitigate_at".to_string(),
                value: mitigate_at,
            });
        }
        if !(mitigate_at >= 0.0 && stop_at > mitigate_at) {
            return Err(AlgebraError::OutOfDomain {
                name: "thresholds".to_string(),
                value: stop_at,
                domain: "stop_at > mitigate_at >= 0".to_string(),
            });
        }
        Ok(RiskThresholds {
            stop_at,
            mitigate_at,
            provenance,
        })
    }

    /// The definition file's example thresholds, as an explicit decision.
    pub fn file_example() -> RiskThresholds {
        RiskThresholds {
            stop_at: 15.0,
            mitigate_at: 8.0,
            provenance: Provenance {
                state: State::Decision,
                source: "coal-harbour-cute-city/algebra-primitives.json: \
                         Risk_helicopter_plot_analogy.note"
                    .to_string(),
                detail: "Example thresholds from the definition file \
                         (R>=15 stop, 8..14 mitigate, <8 accept); thresholds \
                         are a decision, not a law of nature."
                    .to_string(),
            },
        }
    }

    pub fn band(&self, r: &Val) -> RiskBand {
        match r.value() {
            Some(v) if v >= self.stop_at => RiskBand::Stop,
            Some(v) if v >= self.mitigate_at => RiskBand::Mitigate,
            Some(_) => RiskBand::Accept,
            None => RiskBand::Unknown,
        }
    }
}

/// Typed inputs for Risk. m is proven only if the mitigation is observed
/// working — an unobserved mitigation is NotKnown, which makes
/// R_mitigated NotKnown while R stays Known.
#[derive(Debug, Clone)]
pub struct RiskInputs {
    pub l: Input,
    pub s: Input,
    pub e: Input,
    pub m: Input,
}

impl RiskInputs {
    /// Validate: Known L/S must be integers 1..=5; Known E/m fractions.
    pub fn new(l: Input, s: Input, e: Input, m: Input) -> Result<RiskInputs, AlgebraError> {
        check_ordinal(&l)?;
        check_ordinal(&s)?;
        check_fraction(&e)?;
        check_fraction(&m)?;
        Ok(RiskInputs { l, s, e, m })
    }
}

#[derive(Debug, Clone)]
pub struct RiskOutput {
    /// R = L * S * E. NotKnown if L, S, or E is NotKnown.
    pub r: Val,
    /// R * (1 - m). NotKnown if R is NotKnown or m is NotKnown.
    pub r_mitigated: Val,
    /// Typed band from R and the thresholds.
    pub band: RiskBand,
}

/// Risk: R = L * S * E; R_mitigated = R * (1 - m). Infallible: domains
/// were validated at construction.
pub fn risk(
    inputs: &RiskInputs,
    thresholds: &RiskThresholds,
    scenario: &str,
) -> FormulaResult<RiskOutput> {
    let r = inputs
        .l
        .val
        .mul(&inputs.s.val, "risk score")
        .mul(&inputs.e.val, "risk score");
    let one = Val::known(1.0, "fraction");
    let r_mitigated = r.mul(&one.sub(&inputs.m.val, "fraction"), "risk score");
    let band = thresholds.band(&r);
    let band_note = match (r.value(), band) {
        (Some(v), RiskBand::Stop) => format!(
            "band: STOP (R={v} >= {}, thresholds per decision record)",
            thresholds.stop_at
        ),
        (Some(v), RiskBand::Mitigate) => format!(
            "band: MITIGATE (R={v} in [{}, {}), thresholds per decision record)",
            thresholds.mitigate_at, thresholds.stop_at
        ),
        (Some(v), RiskBand::Accept) => format!(
            "band: ACCEPT (R={v} < {}, thresholds per decision record)",
            thresholds.mitigate_at
        ),
        (_, RiskBand::Unknown) => {
            "band: UNKNOWN (R unknown; thresholds cannot be applied to an unknown value)"
                .to_string()
        }
        // Unreachable: band is derived from r.value() by the same match.
        _ => unreachable!("band and R value agree by construction"),
    };
    let mut c = base(
        "Risk_helicopter_plot_analogy",
        "R = L * S * E ; R_mitigated = R * (1 - m)",
        "any_operation",
        scenario,
    );
    c.inputs = vec![
        inputs.l.clone(),
        inputs.s.clone(),
        inputs.e.clone(),
        inputs.m.clone(),
    ];
    c.output = r.clone();
    c.derived = vec![
        Derived {
            name: "R_mitigated".to_string(),
            val: r_mitigated.clone(),
            note: "R * (1 - m). Unknown when m is unknown (mitigation not observed working)."
                .to_string(),
        },
        Derived {
            name: "band".to_string(),
            val: r.clone(),
            note: band_note,
        },
    ];
    FormulaResult {
        output: RiskOutput {
            r,
            r_mitigated,
            band,
        },
        computation: c.finalise(),
    }
}

// ---------------------------------------------------------------------------
// Accumulation
// ---------------------------------------------------------------------------

/// The cap-total check: a typed verdict, not a string to parse.
/// `Unknown` means the total or cap_total is NotKnown — the check is
/// unanswerable, neither PASS nor FAIL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapCheck {
    Pass,
    Fail,
    Unknown,
}

/// Typed inputs for Accumulation_EV. `ev_unit` is the unit of the
/// accumulated stock (e.g. "events"): gains are a FLOW (e.g.
/// "events/day") and EV/total are a STOCK — the units differ, and the
/// stock unit is stated explicitly, never inherited from the flow.
#[derive(Debug, Clone)]
pub struct AccumulationInputs {
    pub gains: Vec<Input>,
    pub cap_stat: Input,
    pub cap_total: Input,
    pub ev_unit: String,
}

impl AccumulationInputs {
    /// Validate: Known caps and gains must be finite and >= 0; the stock
    /// unit must be a non-empty label.
    pub fn new(
        gains: Vec<Input>,
        cap_stat: Input,
        cap_total: Input,
        ev_unit: &str,
    ) -> Result<AccumulationInputs, AlgebraError> {
        if ev_unit.is_empty() {
            return Err(AlgebraError::EmptyUnit);
        }
        check_non_negative(&cap_stat)?;
        check_non_negative(&cap_total)?;
        for g in &gains {
            check_non_negative(g)?;
        }
        Ok(AccumulationInputs {
            gains,
            cap_stat,
            cap_total,
            ev_unit: ev_unit.to_string(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct AccumulationOutput {
    /// Final EV (last step; EV_0 = 0 for empty gains).
    pub final_ev: Val,
    /// total = sum(EV_t). NotKnown if any EV step is NotKnown.
    pub total: Val,
    /// Typed cap verdict: total <= cap_total, or Unknown.
    pub cap_check: CapCheck,
    /// Number of steps where the cap bound.
    pub steps_capped: usize,
    /// Number of steps whose EV is NotKnown.
    pub steps_unknown: usize,
    /// The full EV series, one value per gain.
    pub series: Vec<Val>,
}

/// Accumulation: EV_{t+1} = min(cap_stat, EV_t + gain_t); total = sum(EV).
/// EV_0 = 0. An unknown gain at t makes EV_{t+1} unknown and every later
/// EV unknown (propagation through time — the accumulation has no value
/// after a gap it cannot cross). Infallible: domains were validated at
/// construction.
pub fn accumulation(
    inputs: &AccumulationInputs,
    scenario: &str,
) -> FormulaResult<AccumulationOutput> {
    let unit = inputs.ev_unit.clone();
    let mut ev = Val::known(0.0, &unit);
    let mut series: Vec<Val> = Vec::with_capacity(inputs.gains.len());
    let mut steps_capped = 0usize;
    let mut steps_unknown = 0usize;
    for g in &inputs.gains {
        // Wave90: min(cap, ev+gain) computed directly when all are
        // known — ev+gain overflowing f64 still caps to cap_stat.
        let next = match (ev.value(), g.val.value(), inputs.cap_stat.val.value()) {
            (Some(e), Some(gn), Some(cap)) => {
                let sum = e + gn;
                Val::known(if sum.is_finite() { sum.min(cap) } else { cap }, &unit)
            }
            _ => ev.add(&g.val, &unit).min_with(&inputs.cap_stat.val, &unit),
        };
        match (&ev, &g.val, &next) {
            (
                Val::Known { value: e, .. },
                Val::Known { value: gn, .. },
                Val::Known { value: n, .. },
            ) => {
                if *n < e + gn {
                    steps_capped += 1;
                }
            }
            _ => steps_unknown += 1,
        }
        ev = next.clone();
        series.push(next);
    }
    // Total = sum(EV_t): NotKnown if any EV is NotKnown.
    let mut total = Val::known(0.0, &unit);
    for v in &series {
        total = total.add(v, &unit);
    }
    let cap_check = match (total.value(), inputs.cap_total.val.value()) {
        (Some(t), Some(c)) => {
            if t <= c {
                CapCheck::Pass
            } else {
                CapCheck::Fail
            }
        }
        // Wave124: every step Known and non-negative but the sum
        // overflowed f64 — the total provably exceeds any finite
        // cap_total, so the check FAILs, it is not Unknown.
        (None, Some(_))
            if series
                .iter()
                .all(|v| v.value().is_some_and(|x| x >= 0.0 && x.is_finite())) =>
        {
            CapCheck::Fail
        }
        _ => CapCheck::Unknown,
    };
    let cap_note = match (total.value(), inputs.cap_total.val.value(), cap_check) {
        (Some(t), Some(c), CapCheck::Pass) => {
            format!("cap_total check: total {t} <= cap_total {c}: PASS")
        }
        (Some(t), Some(c), CapCheck::Fail) => {
            format!("cap_total check: total {t} <= cap_total {c}: FAIL — total exceeds cap_total")
        }
        (None, Some(c), CapCheck::Fail) => {
            format!("cap_total check: total overflowed f64 and exceeds cap_total {c}: FAIL")
        }
        _ => "cap_total check: UNKNOWN (total or cap_total unknown)".to_string(),
    };
    let mut c = base(
        "Accumulation_EV_analogy",
        "EV_{t+1} = min(cap_stat, EV_t + gain_t) ; total = sum(EV) <= cap_total",
        "any_accumulation",
        scenario,
    );
    let mut c_inputs = vec![inputs.cap_stat.clone(), inputs.cap_total.clone()];
    c_inputs.extend(inputs.gains.iter().cloned());
    c.inputs = c_inputs;
    let final_ev = series
        .last()
        .cloned()
        .unwrap_or_else(|| Val::known(0.0, &unit));
    c.output = final_ev.clone();
    c.derived = vec![
        Derived {
            name: "total".to_string(),
            val: total.clone(),
            note: cap_note,
        },
        Derived {
            name: "steps_capped".to_string(),
            val: Val::known(steps_capped as f64, "count"),
            note: "Number of steps where the cap bound (EV would have exceeded cap_stat)."
                .to_string(),
        },
        Derived {
            name: "steps_unknown".to_string(),
            val: Val::known(steps_unknown as f64, "count"),
            note: "Number of steps whose EV is NotKnown (unknown gain or unknown cap).".to_string(),
        },
    ];
    FormulaResult {
        output: AccumulationOutput {
            final_ev,
            total,
            cap_check,
            steps_capped,
            steps_unknown,
            series,
        },
        computation: c.finalise(),
    }
}
