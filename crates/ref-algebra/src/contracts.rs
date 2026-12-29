//! Machine-readable I/O contracts for the four formulas.
//!
//! The contract is code, not prose: each formula has a [`Contract`]
//! stating its form, its inputs (name, unit, domain, role), its outputs,
//! and — the W6 addition — a [`MissingRule`] for every input, stating
//! exactly what the formula does when that input is NotKnown. The
//! missing-data table in the W6 report is generated from these contracts
//! (`cargo run --example contracts`), so the documentation cannot drift
//! from the implementation.
//!
//! Consistency is tested, not assumed: `tests::contracts_cover_all_inputs`
//! asserts every input has exactly one missing rule, and the
//! fixture-driven integration tests assert the formulas behave the way
//! the rules say they do.

use serde::{Deserialize, Serialize};

/// Whether an input is data, a decision, or a cap. Decisions and caps are
/// stated explicitly and labelled as such — never hidden in prose, never
/// mistaken for measured data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputRole {
    /// Measured / observed data.
    Data,
    /// An explicitly stated decision (weights, thresholds).
    Decision,
    /// A system cap, stated explicitly (caps are part of the math).
    Cap,
}

/// One input of a formula's contract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputContract {
    /// Input name, matching the field of the formula's typed input struct.
    pub name: &'static str,
    /// Unit of a Known value. Never a bare number.
    pub unit: &'static str,
    /// Domain a Known value must lie in; enforced by the validated
    /// newtypes in `domains.rs` (or refused as a typed error).
    pub domain: &'static str,
    /// Data / decision / cap.
    pub role: InputRole,
    /// Whether the input must be supplied. All W6 inputs are required:
    /// "required" means the slot exists in the typed struct, not that a
    /// value is known — a required input may still be NotKnown.
    pub required: bool,
}

/// One output of a formula's contract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputContract {
    pub name: &'static str,
    pub unit: &'static str,
    pub note: &'static str,
}

/// What a formula does when one named input is NotKnown. Every input of
/// every formula has exactly one rule; the rule names the effect on the
/// output and on each derived value, for all three NotKnown kinds (the
/// kind is preserved — see `value.rs` — so one rule covers false,
/// unknown, and unobserved).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingRule {
    /// Input name this rule covers.
    pub input: &'static str,
    /// Effect on the formula's primary output.
    pub output_effect: &'static str,
    /// Effect on the formula's derived values.
    pub derived_effect: &'static str,
    /// Why: the reasoning, in one sentence.
    pub note: &'static str,
}

/// The full I/O contract of one formula.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contract {
    pub formula: &'static str,
    /// The formula as written in algebra-primitives.json.
    pub form: &'static str,
    pub applies_to: &'static str,
    pub inputs: Vec<InputContract>,
    pub outputs: Vec<OutputContract>,
    /// One rule per input, in input order.
    pub missing: Vec<MissingRule>,
}

pub fn base_viability_contract() -> Contract {
    Contract {
        formula: "BaseViability",
        form: "V_day = (rides * fare) - (rent_day + licence_day + labour_day + energy_day)",
        applies_to: "cute_city_base",
        inputs: vec![
            InputContract { name: "rides", unit: "rides/day", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "fare", unit: "CAD/ride", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "rent_day", unit: "CAD/day", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "licence_day", unit: "CAD/day", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "labour_day", unit: "CAD/day", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "energy_day", unit: "CAD/day", domain: ">= 0", role: InputRole::Data, required: true },
        ],
        outputs: vec![
            OutputContract { name: "V_day", unit: "CAD/day", note: "Daily viability: revenue minus costs." },
            OutputContract { name: "rides_break_even", unit: "rides/day", note: "Symbolic only: fixed_day / (fare - variable_per_ride). Always NotKnown(Unknown) — the inputs do not split costs into fixed/variable." },
        ],
        missing: vec![
            MissingRule { input: "rides", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Revenue is rides * fare; an unknown factor makes revenue unknown, and V_day is revenue minus costs." },
            MissingRule { input: "fare", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Same as rides: fare is the other revenue factor." },
            MissingRule { input: "rent_day", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Costs are a sum; one unknown addend makes the sum unknown." },
            MissingRule { input: "licence_day", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Same as rent_day: one unknown addend poisons the cost sum." },
            MissingRule { input: "labour_day", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Same as rent_day: one unknown addend poisons the cost sum." },
            MissingRule { input: "energy_day", output_effect: "V_day NotKnown (same kind)", derived_effect: "rides_break_even unchanged (already NotKnown)", note: "Same as rent_day: one unknown addend poisons the cost sum." },
        ],
    }
}

pub fn tour_score_contract() -> Contract {
    Contract {
        formula: "TourScore_blend",
        form: "Score = sum_i( w_i * x_i ), sum_i(w_i) = 1, x_i in [0,1], Score in [0,1]",
        applies_to: "cute_city_tour",
        inputs: vec![
            InputContract { name: "w_i", unit: "weight", domain: "[0,1], sum = 1", role: InputRole::Decision, required: true },
            InputContract { name: "x_i", unit: "score [0,1]", domain: "[0,1]", role: InputRole::Data, required: true },
        ],
        outputs: vec![
            OutputContract { name: "Score", unit: "score [0,1]", note: "Weighted blend of the x inputs." },
        ],
        missing: vec![
            MissingRule { input: "w_i", output_effect: "N/A — weights are decisions, always Known; a missing weight is a contract error (WeightsDoNotSum / EmptyTerms), not a NotKnown value.", derived_effect: "N/A", note: "Weights are set by decision, never measured; there is no epistemic state for a weight other than stated." },
            MissingRule { input: "x_i", output_effect: "Score NotKnown (same kind)", derived_effect: "N/A — no derived values", note: "The score is a sum over terms; one unknown term poisons the sum. A zero weight does NOT rescue an unknown x: 0 * NotKnown = NotKnown." },
        ],
    }
}

pub fn risk_contract() -> Contract {
    Contract {
        formula: "Risk_helicopter_plot_analogy",
        form: "R = L * S * E ; R_mitigated = R * (1 - m)",
        applies_to: "any_operation",
        inputs: vec![
            InputContract { name: "L", unit: "ordinal 1..5", domain: "integer 1..=5", role: InputRole::Data, required: true },
            InputContract { name: "S", unit: "ordinal 1..5", domain: "integer 1..=5", role: InputRole::Data, required: true },
            InputContract { name: "E", unit: "fraction", domain: "[0,1]", role: InputRole::Data, required: true },
            InputContract { name: "m", unit: "fraction", domain: "[0,1]", role: InputRole::Data, required: true },
            InputContract { name: "thresholds", unit: "risk score", domain: "stop_at > mitigate_at >= 0", role: InputRole::Decision, required: true },
        ],
        outputs: vec![
            OutputContract { name: "R", unit: "risk score", note: "Unmitigated risk: L * S * E, in [0,25]." },
            OutputContract { name: "R_mitigated", unit: "risk score", note: "R * (1 - m). Unknown when m is unknown (mitigation not observed working)." },
            OutputContract { name: "band", unit: "category", note: "STOP / MITIGATE / ACCEPT by the stated thresholds; UNKNOWN when R is NotKnown — a threshold cannot be applied to an unknown value." },
        ],
        missing: vec![
            MissingRule { input: "L", output_effect: "R NotKnown (same kind)", derived_effect: "R_mitigated NotKnown (same kind); band UNKNOWN", note: "R is a product; one unknown factor makes the product unknown." },
            MissingRule { input: "S", output_effect: "R NotKnown (same kind)", derived_effect: "R_mitigated NotKnown (same kind); band UNKNOWN", note: "Same as L: one unknown factor poisons the product." },
            MissingRule { input: "E", output_effect: "R NotKnown (same kind)", derived_effect: "R_mitigated NotKnown (same kind); band UNKNOWN", note: "Same as L: one unknown factor poisons the product. Note E = 0 (observed zero exposure) is Known and yields R = 0, ACCEPT — distinct from E NotKnown." },
            MissingRule { input: "m", output_effect: "R unaffected (stays Known if L/S/E known)", derived_effect: "R_mitigated NotKnown (same kind as m); band from R as usual", note: "m enters only R_mitigated. An unobserved mitigation (the usual case — m is proven only if observed working) leaves R known and R_mitigated unknown. This is the one input whose absence does NOT poison the primary output." },
            MissingRule { input: "thresholds", output_effect: "N/A — thresholds are a decision, always Known; absent thresholds are a caller error, not a NotKnown value.", derived_effect: "band cannot be computed without thresholds", note: "Thresholds are stated by decision; the formula refuses to band without them." },
        ],
    }
}

pub fn accumulation_contract() -> Contract {
    Contract {
        formula: "Accumulation_EV_analogy",
        form: "EV_{t+1} = min(cap_stat, EV_t + gain_t) ; total = sum(EV) <= cap_total",
        applies_to: "any_accumulation",
        inputs: vec![
            InputContract { name: "gain_t", unit: "flow unit (e.g. events/day)", domain: ">= 0", role: InputRole::Data, required: true },
            InputContract { name: "cap_stat", unit: "stock unit (e.g. events)", domain: ">= 0", role: InputRole::Cap, required: true },
            InputContract { name: "cap_total", unit: "stock unit (e.g. events)", domain: ">= 0", role: InputRole::Cap, required: true },
            InputContract { name: "ev_unit", unit: "unit label", domain: "non-empty string", role: InputRole::Decision, required: true },
        ],
        outputs: vec![
            OutputContract { name: "EV_final", unit: "stock unit", note: "Last EV in the series; EV_0 = 0." },
            OutputContract { name: "total", unit: "stock unit", note: "sum(EV_t) over all steps." },
            OutputContract { name: "cap_check", unit: "category", note: "PASS / FAIL / UNKNOWN: total <= cap_total, or UNKNOWN when total or cap_total is NotKnown." },
            OutputContract { name: "series", unit: "stock unit per step", note: "Full EV series, one value per gain." },
        ],
        missing: vec![
            MissingRule { input: "gain_t", output_effect: "EV at step t and EVERY later step NotKnown (same kind); EV_final NotKnown; total NotKnown", derived_effect: "cap_check UNKNOWN; steps_unknown counts the poisoned steps", note: "Propagation through time: the accumulation has no value after a gap it cannot cross. Earlier steps keep their Known values." },
            MissingRule { input: "cap_stat", output_effect: "Every EV step NotKnown (same kind); EV_final NotKnown; total NotKnown", derived_effect: "cap_check UNKNOWN; steps_unknown counts all steps", note: "The cap enters every step (min with cap_stat), so an unknown cap poisons the whole series from step 1." },
            MissingRule { input: "cap_total", output_effect: "EV_final and series unaffected (cap_total enters no step)", derived_effect: "total stays Known; cap_check UNKNOWN", note: "cap_total is checked against the total only. An unknown cap_total leaves the accumulation computed but the check unanswerable — neither PASS nor FAIL." },
            MissingRule { input: "ev_unit", output_effect: "N/A — the unit label is a caller-stated string, always present; an empty label is refused.", derived_effect: "N/A", note: "The stock unit is stated explicitly, never inherited from the flow unit (W3 bug §4.5)." },
        ],
    }
}

/// All four contracts, in definition-file order.
pub fn all_contracts() -> Vec<Contract> {
    vec![
        base_viability_contract(),
        tour_score_contract(),
        risk_contract(),
        accumulation_contract(),
    ]
}
