//! org-029 — Reference organelle: policy-gate-evaluator (codon `pg`).
//!
//! Deterministic evaluation of ordered hard gates over caller-supplied
//! policy data (GAP-04 in the 2026-11-22 decomposition map: six scoped
//! softwares — SUB, WRK, EXC, RTR, VAN, MCP — hand-roll the same gate
//! stack today: EXC's `govern.rs` 11-gate governor, MCP's governor
//! server, VAN's `oracle_gates.rs`, WRK's govern core, the ai-router's
//! fail-closed tier policy, the substrate host's domain checks).
//!
//! The doctrine this crate is built under (Zack, 2026-11-21):
//! **telemetry and granular reporting are good; hardcoded policy rules
//! are bad.**  Every policy value — every threshold, every gate name,
//! every behaviour on an empty policy or a missing input — is a
//! caller-supplied knob expressed as data.  This crate ships **no
//! presets, no named groupings, and no defaults**: the [`Policy`]
//! struct deserializes only from data that states its own
//! configuration in full, and the evaluator contributes nothing but
//! the semantics of comparison and conjunction.  The organelle
//! evaluates; it does not legislate.
//!
//! A caller supplies:
//!
//! * a [`Policy`] — an ordered list of [`Gate`]s, each a list of
//!   [`Predicate`]s over named inputs with caller-chosen thresholds;
//! * the [`Inputs`] — named JSON values (number / boolean / string /
//!   array).  Time, quota counters, capability lists and every other
//!   fact are inputs; evaluation itself reads no clock, no RNG, no
//!   environment, and performs no I/O.
//!
//! and gets back an [`Evaluation`]: the verdict plus the complete
//! trace — every gate, every predicate, its input name, the actual
//! value seen, the threshold it was compared against, and its
//! individual outcome — with a sha256 over the canonical trace so the
//! whole record drops straight into a receipt or an evidence log.
//!
//! Evaluation semantics (the evaluator's contract, not policy):
//!
//! * Gates run in the caller's order.  Inside a gate, **every**
//!   predicate is evaluated — no intra-gate short-circuit — so the
//!   trace always shows the full state of the gate that failed.
//! * The first failing gate ends the run.  Every later gate still
//!   appears in the trace with outcome
//!   [`GateOutcome::NotEvaluated`], and each of its predicates appears
//!   with [`PredicateOutcome::NotEvaluated`] and no actual value.
//!   Nothing is silently omitted — the same honesty EXC's governor
//!   hand-codes as its `vacuous()` trace entries, generated here so a
//!   gate can never be absent from the record by accident.
//! * A predicate that cannot be proven true has not passed: a missing
//!   input, a type mismatch, or a malformed predicate are each
//!   recorded with their own outcome label and fail their gate —
//!   unless the caller's policy data configures the missing-input
//!   case as an evaluation error instead.  Either way the behaviour
//!   is the caller's stated choice, never a rule of this crate.

#[cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
#[cfg(feature = "organelle")]
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

/// The named values a policy is evaluated against.  A `BTreeMap`, so
/// iteration and serialization order are part of the determinism
/// contract.  Values are plain JSON: number, boolean, string, array
/// (for `in` / `contains`), or null (a present null is a value; an
/// absent key is a missing input — the two are distinct in the trace).
pub type Inputs = BTreeMap<String, Value>;

// ---------------------------------------------------------------------
// Policy as data.  Every field is required: there are no serde
// defaults in this crate, because a default would be a rule the
// caller never stated.
// ---------------------------------------------------------------------

/// What to do when the policy contains no gates at all.  Stated by
/// the caller in the policy data; the crate has no opinion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmptyPolicy {
    /// An empty policy denies.  The trace is empty and no gate is
    /// named as failed — the record shows the denial came from the
    /// caller's configuration, not from any gate.
    Deny,
    /// An empty policy is a caller error: evaluation returns
    /// [`PolicyError`] and no verdict is produced.
    Error,
}

/// What to do when a predicate's named input is absent from the
/// inputs.  Stated by the caller in the policy data.  (The `exists`
/// operator is exempt: for `exists`, absence *is* the evaluated
/// fact, so it yields a plain pass/fail, never this path.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingInput {
    /// The predicate is recorded with
    /// [`PredicateOutcome::MissingInput`] and fails its gate.
    Fail,
    /// Evaluation aborts with [`PolicyError`]; no verdict or trace
    /// is produced.
    Error,
}

/// A complete policy, expressed as data.  Deserializing a `Policy`
/// from JSON requires every field — `on_empty`, `on_missing_input`,
/// and `gates` — because each one is a decision the caller must
/// make explicitly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Behaviour when `gates` is empty.  Caller-stated, required.
    pub on_empty: EmptyPolicy,
    /// Behaviour when a predicate's input is absent.  Caller-stated,
    /// required.
    pub on_missing_input: MissingInput,
    /// The gates, in the caller's evaluation order.
    pub gates: Vec<Gate>,
}

/// One named hard gate: a conjunction of predicates.  The gate
/// passes iff every predicate passes.  A gate with no predicates
/// passes vacuously — the standard semantics of conjunction — and
/// its trace entry shows the empty predicate list, so the vacuity
/// is on the record rather than hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// Caller-chosen gate name (e.g. `QUOTA`).  Names are the
    /// caller's vocabulary; the crate attaches no meaning to them.
    pub name: String,
    pub predicates: Vec<Predicate>,
}

/// A single comparison over one named input.  `threshold` is the
/// caller-chosen value the input is compared against; it is
/// required for every operator except `exists` and `is_true`,
/// which take none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Predicate {
    /// Name of the input to read.
    pub input: String,
    pub op: Op,
    /// Caller-chosen comparison value.  Must be present for all
    /// operators except `exists` / `is_true`, and absent for those
    /// two; a predicate that violates this is recorded as
    /// [`PredicateOutcome::InvalidPredicate`] and fails its gate.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_some_value"
    )]
    pub threshold: Option<Value>,
}

/// Wave119: `Option<Value>` deserializes a present JSON null to
/// `None`, erasing the absent-vs-present-null distinction the trace
/// contract promises. Present (even null) is `Some`.
fn de_some_value<'de, D>(d: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(d).map(Some)
}

/// The comparison vocabulary.  This is semantics, not policy: the
/// operators define what comparison *means*; every value compared
/// is caller data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// numeric: actual < threshold
    Lt,
    /// numeric: actual <= threshold
    Le,
    /// numeric: actual > threshold
    Gt,
    /// numeric: actual >= threshold
    Ge,
    /// any type: actual == threshold (JSON equality)
    Eq,
    /// any type: actual != threshold (JSON equality)
    Ne,
    /// threshold is an array: actual is an element of it
    In,
    /// string contains substring, or array contains element
    Contains,
    /// the input is present (any value, including null); takes no
    /// threshold
    Exists,
    /// the input is the boolean `true`; takes no threshold
    IsTrue,
}

impl Op {
    fn needs_threshold(self) -> bool {
        !matches!(self, Op::Exists | Op::IsTrue)
    }
}

// ---------------------------------------------------------------------
// Trace + verdict.  Everything here is evidence: serializable,
// deterministic, and complete by construction.
// ---------------------------------------------------------------------

/// The individual outcome of one predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredicateOutcome {
    Passed,
    Failed,
    /// The named input was absent and the policy configured
    /// missing inputs to fail their predicate.
    MissingInput,
    /// The actual value (or threshold) has a type the operator
    /// cannot compare (e.g. `lt` over a string).
    TypeMismatch,
    /// The predicate itself is malformed (threshold present where
    /// the operator takes none, or absent where it requires one;
    /// `in` with a non-array threshold).
    InvalidPredicate,
    /// An earlier gate failed; this predicate was never evaluated.
    NotEvaluated,
}

/// One predicate's full trace record: what was asked, what was
/// seen, what it was compared against, and how it came out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PredicateTrace {
    pub input: String,
    pub op: Op,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_some_value"
    )]
    pub threshold: Option<Value>,
    /// The actual input value, or `None` when the input was absent
    /// or the predicate was not evaluated.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_some_value"
    )]
    pub actual: Option<Value>,
    pub outcome: PredicateOutcome,
}

/// The outcome of one gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateOutcome {
    Passed,
    Failed,
    /// An earlier gate failed; this gate was never evaluated.
    NotEvaluated,
}

/// One gate's trace record: every predicate in the gate, accounted
/// for, evaluated or explicitly not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateTrace {
    pub gate: String,
    pub outcome: GateOutcome,
    pub predicates: Vec<PredicateTrace>,
}

/// The verdict.  `Allow` iff every gate passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Allow,
    Deny,
}

/// The complete result of an evaluation: verdict + full trace +
/// the sha256 of the canonical trace record, ready to embed in a
/// receipt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evaluation {
    pub verdict: Verdict,
    /// Name of the gate that failed, or `None` on allow — and also
    /// `None` when an empty policy denies by caller configuration,
    /// so the record never attributes a denial to a gate that did
    /// not make it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_gate: Option<String>,
    pub trace: Vec<GateTrace>,
    /// sha256 (hex) over the canonical JSON of
    /// `{verdict, failed_gate, trace}`.
    pub trace_sha256: String,
}

/// An evaluation the caller's own configuration asked to abort:
/// an empty policy under [`EmptyPolicy::Error`], or a missing
/// input under [`MissingInput::Error`].  Never produced by a rule
/// of this crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyError(pub String);

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "policy-gate: {}", self.0)
    }
}

impl std::error::Error for PolicyError {}

// ---------------------------------------------------------------------
// Evaluation.  Pure: no clock, no RNG, no I/O, no environment.
// ---------------------------------------------------------------------

/// Evaluate `policy` against `inputs`, deterministically.
///
/// Same policy data + same inputs always produce a byte-identical
/// [`Evaluation`] (including `trace_sha256`): inputs iterate in
/// `BTreeMap` order, gates and predicates in the caller's order,
/// and the trace hash is taken over serde_json's canonical
/// (sorted-key) serialization.
// ---------------------------------------------------------------------
// Signed policy revisions (row 14): admission vs simulation.
//
// `evaluate` above is simulation: the caller supplies policy AND inputs,
// so its Allow authorizes nothing. The admission entry point is
// `evaluate_signed`: the policy arrives as a `SignedPolicyRevision`
// HMAC-signed under an operator key the caller does not hold (key
// custody = row 5, Zack gate; this crate only verifies), with the
// revision digest pinned so receipts can name exactly what was judged.
// A caller who edits a threshold to obtain Allow breaks the signature
// and gets an error, never an Allow. Inputs remain caller-supplied
// data — binding them to authoritative sources is the host's job
// (rows 8/281); what this closes is caller-edited policy.
/// An operator-signed policy revision: policy + epoch + HMAC tag over
/// the canonical JSON of `{epoch, policy}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedPolicyRevision {
    pub epoch: u64,
    pub policy: Policy,
    /// HMAC-SHA256 hex tag under the operator policy key.
    pub tag: String,
}

impl SignedPolicyRevision {
    fn canonical(epoch: u64, policy: &Policy) -> Vec<u8> {
        // Sorted-key canonical form (see finish): plain serialization is
        // insertion-ordered under serde_json preserve_order unification.
        canonical_json(&serde_json::json!({"epoch": epoch, "policy": policy})).into_bytes()
    }

    /// Sign a revision. Operator-side only: whoever holds `key` is the
    /// policy authority. Hosts/admission paths must never call this
    /// with a caller-influenced policy.
    pub fn sign(key: &[u8; 32], epoch: u64, policy: Policy) -> Self {
        use hmac::{Hmac, Mac};
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
        mac.update(&Self::canonical(epoch, &policy));
        Self {
            epoch,
            policy,
            tag: hex::encode(mac.finalize().into_bytes()),
        }
    }

    /// sha256 hex digest of the canonical revision — pin this in receipts.
    pub fn digest(&self) -> String {
        hex::encode(Sha256::digest(Self::canonical(self.epoch, &self.policy)))
    }

    pub fn verify(&self, key: &[u8; 32]) -> Result<(), PolicyError> {
        // Depth/size budget before canonical serialization recurses.
        validate_policy_inputs(&self.policy, &Inputs::default())?;
        use hmac::{Hmac, Mac};
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
        mac.update(&Self::canonical(self.epoch, &self.policy));
        if self.tag.len() != 64
            || !self
                .tag
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(PolicyError(
                "signed policy: tag must be 64 lowercase hex chars".to_string(),
            ));
        }
        let tag = hex::decode(&self.tag)
            .map_err(|_| PolicyError("signed policy: malformed tag".to_string()))?;
        mac.verify_slice(&tag)
            .map_err(|_| PolicyError("signed policy: signature invalid".to_string()))
    }
}

/// Admission evaluation: verify the operator signature first; an
/// unsigned or caller-edited policy is an error, never an Allow.
/// Returns the evaluation plus the pinned revision digest for receipts.
pub fn evaluate_signed(
    key: &[u8; 32],
    revision: &SignedPolicyRevision,
    inputs: &Inputs,
) -> Result<(Evaluation, String), PolicyError> {
    revision.verify(key)?;
    let digest = revision.digest();
    Ok((evaluate(&revision.policy, inputs)?, digest))
}

fn brief(s: &str) -> String {
    echo(s)
}
/// Wave154: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave154: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
#[cfg(feature = "organelle")]
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
#[cfg(feature = "organelle")]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| OrganelleError::new("rejected", format!("{key}: missing required field")))
}

fn clean_identity(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
}
fn value_budget(v: &Value, depth: usize, total: &mut usize) -> Result<(), PolicyError> {
    if depth > 64 {
        return Err(PolicyError("value nested too deeply".into()));
    }
    match v {
        Value::String(s) => *total += s.len(),
        Value::Array(a) => {
            if a.len() > 100_000 {
                return Err(PolicyError("array too long".into()));
            }
            for item in a {
                value_budget(item, depth + 1, total)?;
            }
        }
        Value::Object(o) => {
            if o.len() > 100_000 {
                return Err(PolicyError("object too large".into()));
            }
            for (k, item) in o {
                *total += k.len();
                value_budget(item, depth + 1, total)?;
            }
        }
        _ => {}
    }
    if *total > 1_000_000 {
        return Err(PolicyError("value exceeds 1000000 total chars".into()));
    }
    Ok(())
}
fn validate_policy_inputs(policy: &Policy, inputs: &Inputs) -> Result<(), PolicyError> {
    if policy.gates.len() > 100_000 || inputs.len() > 100_000 {
        return Err(PolicyError("policy/inputs too large".into()));
    }
    let mut total = 0usize;
    let mut gate_names = std::collections::HashSet::new();
    let mut n_pred = 0usize;
    for gate in &policy.gates {
        if !clean_identity(&gate.name) {
            return Err(PolicyError(
                "gate names must be clean strings <= 4096 chars, no invisible/control".into(),
            ));
        }
        if !gate_names.insert(gate.name.as_str()) {
            return Err(PolicyError(format!(
                "duplicate gate name {}",
                brief(&gate.name)
            )));
        }
        n_pred += gate.predicates.len();
        if n_pred > 100_000 {
            return Err(PolicyError("too many predicates".into()));
        }
        for pred in &gate.predicates {
            if !clean_identity(&pred.input) {
                return Err(PolicyError(
                    "predicate inputs must be clean strings <= 4096 chars, no invisible/control"
                        .into(),
                ));
            }
            if let Some(t) = &pred.threshold {
                value_budget(t, 0, &mut total)?;
            }
        }
    }
    for (k, v) in inputs {
        if !clean_identity(k) {
            return Err(PolicyError(
                "input names must be clean strings <= 4096 chars, no invisible/control".into(),
            ));
        }
        value_budget(v, 0, &mut total)?;
    }
    Ok(())
}

pub fn evaluate(policy: &Policy, inputs: &Inputs) -> Result<Evaluation, PolicyError> {
    validate_policy_inputs(policy, inputs)?;
    if policy.gates.is_empty() {
        return match policy.on_empty {
            EmptyPolicy::Deny => Ok(finish(Verdict::Deny, None, Vec::new())),
            EmptyPolicy::Error => Err(PolicyError(
                "empty policy: caller configured on_empty = error".to_string(),
            )),
        };
    }

    let mut trace: Vec<GateTrace> = Vec::with_capacity(policy.gates.len());
    let mut failed_gate: Option<String> = None;

    for gate in &policy.gates {
        if failed_gate.is_some() {
            // Short-circuit honesty: the gate and every one of its
            // predicates appear in the trace, marked not evaluated.
            trace.push(GateTrace {
                gate: gate.name.clone(),
                outcome: GateOutcome::NotEvaluated,
                predicates: gate
                    .predicates
                    .iter()
                    .map(|p| PredicateTrace {
                        input: p.input.clone(),
                        op: p.op,
                        threshold: p.threshold.clone(),
                        actual: None,
                        outcome: PredicateOutcome::NotEvaluated,
                    })
                    .collect(),
            });
            continue;
        }

        // No intra-gate short-circuit: every predicate is evaluated
        // so the trace shows the gate's full state.
        let mut predicates: Vec<PredicateTrace> = Vec::with_capacity(gate.predicates.len());
        let mut gate_passed = true;
        for p in &gate.predicates {
            let t = eval_predicate(p, inputs, policy.on_missing_input)?;
            if t.outcome != PredicateOutcome::Passed {
                gate_passed = false;
            }
            predicates.push(t);
        }
        if !gate_passed {
            failed_gate = Some(gate.name.clone());
        }
        trace.push(GateTrace {
            gate: gate.name.clone(),
            outcome: if gate_passed {
                GateOutcome::Passed
            } else {
                GateOutcome::Failed
            },
            predicates,
        });
    }

    let verdict = if failed_gate.is_none() {
        Verdict::Allow
    } else {
        Verdict::Deny
    };
    Ok(finish(verdict, failed_gate, trace))
}

fn eval_predicate(
    p: &Predicate,
    inputs: &Inputs,
    on_missing_input: MissingInput,
) -> Result<PredicateTrace, PolicyError> {
    let actual = inputs.get(&p.input).cloned();
    let trace = |actual: Option<Value>, outcome: PredicateOutcome| PredicateTrace {
        input: p.input.clone(),
        op: p.op,
        threshold: p.threshold.clone(),
        actual,
        outcome,
    };

    // Predicate shape first: a malformed predicate is recorded as
    // such and fails — it is never silently reinterpreted.
    if p.op.needs_threshold() != p.threshold.is_some() {
        return Ok(trace(actual, PredicateOutcome::InvalidPredicate));
    }
    if p.op == Op::In && !p.threshold.as_ref().map(Value::is_array).unwrap_or(false) {
        return Ok(trace(actual, PredicateOutcome::InvalidPredicate));
    }
    // Wave154: an empty `in` threshold can never pass — malformed,
    // like the empty contains needle, not a plain failure.
    if p.op == Op::In
        && p.threshold
            .as_ref()
            .and_then(Value::as_array)
            .is_some_and(|a| a.is_empty())
    {
        return Ok(trace(actual, PredicateOutcome::InvalidPredicate));
    }
    // Wave119: an empty needle is contained in every string — a
    // gate that cannot fail is malformed, not a pass.
    if p.op == Op::Contains && p.threshold.as_ref().and_then(Value::as_str) == Some("") {
        return Ok(trace(actual, PredicateOutcome::InvalidPredicate));
    }

    // `exists`: absence is the evaluated fact, not a missing input.
    if p.op == Op::Exists {
        return Ok(match actual {
            Some(v) => trace(Some(v), PredicateOutcome::Passed),
            None => trace(None, PredicateOutcome::Failed),
        });
    }

    let actual = match actual {
        Some(v) => v,
        None => {
            return match on_missing_input {
                MissingInput::Fail => Ok(trace(None, PredicateOutcome::MissingInput)),
                MissingInput::Error => Err(PolicyError(format!(
                    "missing input '{}': caller configured on_missing_input = error",
                    brief(&p.input)
                ))),
            }
        }
    };

    let outcome = compare(p.op, &actual, p.threshold.as_ref());
    Ok(trace(Some(actual), outcome))
}

/// The comparison semantics.  Returns `Passed` / `Failed` for a
/// genuine comparison, `TypeMismatch` when the values' types do not
/// support the operator.  Threshold presence has already been
/// validated by the caller.
fn compare(op: Op, actual: &Value, threshold: Option<&Value>) -> PredicateOutcome {
    use PredicateOutcome::*;
    match op {
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let Some(t) = threshold else {
                return TypeMismatch;
            };
            let Some(ord) = compare_numbers(actual, t) else {
                return TypeMismatch;
            };
            use std::cmp::Ordering::*;
            let pass = match op {
                Op::Lt => ord == Less,
                Op::Le => ord != Greater,
                Op::Gt => ord == Greater,
                _ => ord != Less,
            };
            if pass {
                Passed
            } else {
                Failed
            }
        }
        // Wave119: JSON numeric equality is numeric (1 == 1.0,
        // -0.0 == 0), recursively — representation is not a value.
        Op::Eq => {
            if threshold.is_some_and(|t| json_equal(t, actual)) {
                Passed
            } else {
                Failed
            }
        }
        Op::Ne => {
            if !threshold.is_some_and(|t| json_equal(t, actual)) {
                Passed
            } else {
                Failed
            }
        }
        Op::In => {
            // Threshold array-ness validated before compare.
            let Some(Value::Array(items)) = threshold else {
                return InvalidPredicate;
            };
            if items.iter().any(|item| json_equal(item, actual)) {
                Passed
            } else {
                Failed
            }
        }
        Op::Contains => match (actual, threshold) {
            (Value::String(haystack), Some(Value::String(needle))) => {
                if haystack.contains(needle.as_str()) {
                    Passed
                } else {
                    Failed
                }
            }
            (Value::Array(items), Some(needle)) => {
                if items.iter().any(|item| json_equal(item, needle)) {
                    Passed
                } else {
                    Failed
                }
            }
            _ => TypeMismatch,
        },
        Op::IsTrue => match actual {
            Value::Bool(true) => Passed,
            Value::Bool(false) => Failed,
            _ => TypeMismatch,
        },
        // `exists` is fully handled in eval_predicate.
        Op::Exists => Passed,
    }
}

/// Exact numeric ordering: integers compare in i128 (no 2^53 rounding);
/// int-vs-float compares exactly when the float is integral/in range,
/// otherwise by float order (a non-integral float cannot equal an int).
fn json_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => {
            compare_numbers(a, b) == Some(std::cmp::Ordering::Equal)
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| json_equal(u, v))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_equal(v, w)))
        }
        _ => a == b,
    }
}

fn compare_numbers(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let int_of = |v: &Value| -> Option<i128> {
        v.as_i64()
            .map(i128::from)
            .or_else(|| v.as_u64().map(i128::from))
    };
    match (int_of(a), int_of(b)) {
        (Some(x), Some(y)) => Some(x.cmp(&y)),
        (Some(x), None) => {
            let f = b.as_f64()?;
            if !f.is_finite() {
                return None;
            }
            if f >= 1.7e38 {
                return Some(Ordering::Less);
            }
            if f <= -1.7e38 {
                return Some(Ordering::Greater);
            }
            if f.fract() == 0.0 {
                Some(x.cmp(&(f as i128)))
            } else if (x as f64) < f {
                // x integral, f non-integral: float order is exact here
                // unless x rounds past f; guard with floor comparison.
                Some(if x <= f.floor() as i128 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                })
            } else {
                Some(Ordering::Greater)
            }
        }
        (None, Some(_)) => compare_numbers(b, a).map(|o| o.reverse()),
        (None, None) => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

fn finish(verdict: Verdict, failed_gate: Option<String>, trace: Vec<GateTrace>) -> Evaluation {
    // The digest covers exactly the fields a receipt needs to bind:
    // verdict, failing gate, and the full trace. Canonicalized with
    // recursively sorted keys: serde_json's Map is insertion-ordered
    // whenever any crate in the build enables `preserve_order`
    // (feature unification — ref-truth-store's dev-dependency does),
    // so plain serialization is NOT canonical in a workspace build.
    let digest_input = serde_json::json!({
        "verdict": verdict,
        "failed_gate": failed_gate,
        "trace": trace,
    });
    let trace_sha256 = hex::encode(Sha256::digest(canonical_json(&digest_input).as_bytes()));

    Evaluation {
        verdict,
        failed_gate,
        trace,
        trace_sha256,
    }
}

/// Canonical JSON: object keys sorted recursively, independent of
/// serde_json's `preserve_order` feature. Feature unification means
/// any crate in a composed build (e.g. ref-truth-store's adversarial
/// dev-dependency) can switch serde_json's Map to insertion order;
/// hashes/bytes derived from plain `to_vec` would then silently
/// change with the build graph. Sorting here makes them stable.
fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).expect("string key serializes"),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        serde_json::Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------
// Organelle surface.  One op: `evaluate`.  The organelle is a pure
// function in a manifest: ReadOnly, no capabilities, no state.
// ---------------------------------------------------------------------

#[cfg(feature = "organelle")]
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "policy-gate".to_string(),
        codon: "pg".to_string(),
        version: "1.0.0".to_string(),
        description: "deterministic ordered hard-gate evaluator over caller-supplied policy data; \
             returns verdict + complete evaluation trace; ships no presets, groupings or defaults; \
             gate/input identities no invisible/control; empty in threshold is an invalid predicate; \
             missing/null/mistyped fields distinct"
            .to_string(),
        contracts: vec![Contract {
            op: "evaluate".to_string(),
            description:
                "evaluate {policy, inputs} -> {verdict, failed_gate, trace, trace_sha256}; \
                 policy is data in full (on_empty, on_missing_input, gates with thresholds); \
                 evaluation is pure — time and every other fact arrive as inputs"
                    .to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["policy", "inputs"],
                "properties": {
                    "policy": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["on_empty", "on_missing_input", "gates"],
                        "properties": {
                            "on_empty": {"type": "string", "enum": ["deny", "error"]},
                            "on_missing_input": {"type": "string", "enum": ["fail", "error"]},
                            "gates": {"type": "array", "maxItems": 100000, "items": {
                                "type": "object", "additionalProperties": false,
                                "required": ["name", "predicates"],
                                "properties": {
                                    "name": {"type": "string", "minLength": 1, "maxLength": 4096},
                                    "predicates": {"type": "array", "maxItems": 100000, "items": {
                                        "type": "object", "additionalProperties": false,
                                        "required": ["input", "op"],
                                        "properties": {
                                            "input": {"type": "string", "minLength": 1, "maxLength": 4096},
                                            "op": {"type": "string", "enum": ["lt", "le", "gt", "ge", "eq", "ne", "in", "contains", "exists", "is_true"]},
                                            "threshold": {}
                                        }
                                    }}
                                }
                            }}
                        }
                    },
                    "inputs": {"type": "object"}
                }
            }),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

#[cfg(feature = "organelle")]
pub struct PolicyGate {
    manifest: OrganelleManifest,
}

/// Wave154: CLI surface entry (envelope op/input), same handle path.
#[cfg(feature = "organelle")]
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let host = organelle_host::Host::new();
    organelle().handle(&CallContext::new("cli", vec![]), &*host, op, input.clone())
}

#[cfg(feature = "organelle")]
pub fn organelle() -> std::sync::Arc<dyn Organelle> {
    std::sync::Arc::new(PolicyGate {
        manifest: manifest(),
    })
}

#[cfg(feature = "organelle")]
impl Organelle for PolicyGate {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "evaluate" => {
                let obj = input.as_object().ok_or_else(|| {
                    OrganelleError::new(
                        "rejected",
                        format!("input must be an object, got {}", shape(&input)),
                    )
                })?;
                for k in obj.keys() {
                    if !["policy", "inputs"].contains(&k.as_str()) {
                        return Err(OrganelleError::new(
                            "rejected",
                            format!("unknown field {}", echo(k)),
                        ));
                    }
                }
                let policy_v = field(&input, "policy")?;
                if !policy_v.is_object() {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("policy must be an object, got {}", shape(policy_v)),
                    ));
                }
                let policy: Policy = serde_json::from_value(policy_v.clone())
                    .map_err(|e| OrganelleError::new("rejected", format!("policy: {e}")))?;
                let inputs_value = field(&input, "inputs")?;
                if !inputs_value.is_object() {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!(
                            "inputs must be an object of named values, got {}",
                            shape(inputs_value)
                        ),
                    ));
                }
                let inputs: Inputs = serde_json::from_value(inputs_value.clone())
                    .map_err(|e| OrganelleError::new("rejected", format!("inputs: {e}")))?;
                let evaluation = evaluate(&policy, &inputs)
                    .map_err(|e| OrganelleError::new("rejected", e.to_string()))?;
                serde_json::to_value(&evaluation)
                    .map_err(|e| OrganelleError::failed(format!("serialize evaluation: {e}")))
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            ))),
        }
    }
}

// ---------------------------------------------------------------------
// Tests.  The four required proofs are determinism,
// trace completeness + short-circuit honesty, no-built-in-policy,
// and caller-configured missing-input behaviour; the rest pin the
// comparison semantics.
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inputs(pairs: &[(&str, Value)]) -> Inputs {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn pred(input: &str, op: Op, threshold: Option<Value>) -> Predicate {
        Predicate {
            input: input.to_string(),
            op,
            threshold,
        }
    }

    fn policy(gates: Vec<Gate>) -> Policy {
        Policy {
            on_empty: EmptyPolicy::Deny,
            on_missing_input: MissingInput::Fail,
            gates,
        }
    }

    /// A three-gate policy in the estate's usual shape.  Every
    /// threshold here is test data, chosen by this test — the crate
    /// ships none.
    fn three_gate_policy() -> Policy {
        policy(vec![
            Gate {
                name: "IDENTITY".to_string(),
                predicates: vec![pred("authenticated", Op::IsTrue, None)],
            },
            Gate {
                name: "QUOTA".to_string(),
                predicates: vec![
                    pred("quota_used", Op::Le, Some(json!(40))),
                    pred("quota_window_open", Op::IsTrue, None),
                ],
            },
            Gate {
                name: "INTEGRITY".to_string(),
                predicates: vec![pred("seal_ok", Op::IsTrue, None)],
            },
        ])
    }

    #[test]
    fn signed_revision_admission_and_tamper_denial() {
        // Row 14: admission path. Operator signs; caller cannot edit.
        let key = [5u8; 32];
        let rev = SignedPolicyRevision::sign(&key, 1, three_gate_policy());
        let i = inputs(&[
            ("authenticated", json!(true)),
            ("quota_used", json!(41)),
            ("quota_window_open", json!(true)),
            ("seal_ok", json!(true)),
        ]);
        let (ev, digest) = evaluate_signed(&key, &rev, &i).unwrap();
        assert_eq!(ev.verdict, Verdict::Deny); // 41 > 40, honestly denied
        assert_eq!(digest, rev.digest());
        // Negative control: caller loosens the threshold to obtain Allow.
        let mut forged = rev.clone();
        forged.policy.gates[1].predicates[0].threshold = Some(json!(9999));
        assert!(
            evaluate_signed(&key, &forged, &i).is_err(),
            "caller-edited policy must error, never Allow"
        );
        // Wrong operator key also refused.
        assert!(evaluate_signed(&[6u8; 32], &rev, &i).is_err());
        // Digest changes with any policy mutation (receipt pinning).
        assert_ne!(forged.digest(), rev.digest());
    }

    #[test]
    fn determinism_byte_identical() {
        let p = three_gate_policy();
        let i = inputs(&[
            ("authenticated", json!(true)),
            ("quota_used", json!(41)),
            ("quota_window_open", json!(true)),
            ("seal_ok", json!(true)),
        ]);
        let a = evaluate(&p, &i).unwrap();
        let b = evaluate(&p, &i).unwrap();
        assert_eq!(a, b);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap(),
            "same policy + same inputs must serialize byte-identically"
        );
        assert_eq!(a.trace_sha256.len(), 64);
        // And the verdict for this data: quota 41 > 40 fails QUOTA.
        assert_eq!(a.verdict, Verdict::Deny);
        assert_eq!(a.failed_gate.as_deref(), Some("QUOTA"));
    }

    #[test]
    fn trace_completeness_and_short_circuit_honesty() {
        let p = three_gate_policy();
        let i = inputs(&[
            ("authenticated", json!(true)),
            ("quota_used", json!(41)),
            ("quota_window_open", json!(false)),
            ("seal_ok", json!(true)),
        ]);
        let ev = evaluate(&p, &i).unwrap();
        // Every gate is in the trace, in order.
        assert_eq!(ev.trace.len(), 3);
        assert_eq!(ev.trace[0].gate, "IDENTITY");
        assert_eq!(ev.trace[0].outcome, GateOutcome::Passed);
        assert_eq!(ev.trace[1].gate, "QUOTA");
        assert_eq!(ev.trace[1].outcome, GateOutcome::Failed);
        // No intra-gate short-circuit: both QUOTA predicates were
        // evaluated even though the first already failed.
        assert_eq!(ev.trace[1].predicates.len(), 2);
        assert_eq!(ev.trace[1].predicates[0].outcome, PredicateOutcome::Failed);
        assert_eq!(ev.trace[1].predicates[0].actual, Some(json!(41)));
        assert_eq!(ev.trace[1].predicates[0].threshold, Some(json!(40)));
        assert_eq!(ev.trace[1].predicates[1].outcome, PredicateOutcome::Failed);
        // The gate after the failure is present, explicitly marked
        // not evaluated, predicate and all — never omitted.
        assert_eq!(ev.trace[2].gate, "INTEGRITY");
        assert_eq!(ev.trace[2].outcome, GateOutcome::NotEvaluated);
        assert_eq!(ev.trace[2].predicates.len(), 1);
        assert_eq!(
            ev.trace[2].predicates[0].outcome,
            PredicateOutcome::NotEvaluated
        );
        assert_eq!(ev.trace[2].predicates[0].actual, None);
        // Total accounting: 1 + 2 + 1 predicates, all present.
        let total: usize = ev.trace.iter().map(|g| g.predicates.len()).sum();
        assert_eq!(total, 4);
    }

    #[test]
    fn empty_policy_never_invents_a_rule() {
        let i = inputs(&[("anything", json!(true))]);
        // Caller configured Deny: verdict is Deny, the trace is
        // empty, and NO gate is blamed — the denial is recorded as
        // the caller's configuration, not a rule of this crate.
        let deny = Policy {
            on_empty: EmptyPolicy::Deny,
            on_missing_input: MissingInput::Fail,
            gates: vec![],
        };
        let ev = evaluate(&deny, &i).unwrap();
        assert_eq!(ev.verdict, Verdict::Deny);
        assert_eq!(ev.failed_gate, None);
        assert!(ev.trace.is_empty());
        // Caller configured Error: evaluation errors, no verdict.
        let error = Policy {
            on_empty: EmptyPolicy::Error,
            on_missing_input: MissingInput::Fail,
            gates: vec![],
        };
        assert!(evaluate(&error, &i).is_err());
        // And the configuration itself cannot be left unstated:
        // policy data missing the behaviour fields does not parse.
        assert!(serde_json::from_value::<Policy>(json!({"gates": []})).is_err());
        assert!(
            serde_json::from_value::<Policy>(json!({"on_empty": "deny", "gates": []})).is_err()
        );
    }

    #[test]
    fn missing_input_is_caller_configured() {
        let gate = Gate {
            name: "QUOTA".to_string(),
            predicates: vec![pred("quota_used", Op::Le, Some(json!(40)))],
        };
        let i = inputs(&[]); // quota_used absent
        let fail = Policy {
            on_empty: EmptyPolicy::Deny,
            on_missing_input: MissingInput::Fail,
            gates: vec![gate.clone()],
        };
        let ev = evaluate(&fail, &i).unwrap();
        assert_eq!(ev.verdict, Verdict::Deny);
        assert_eq!(
            ev.trace[0].predicates[0].outcome,
            PredicateOutcome::MissingInput
        );
        assert_eq!(ev.trace[0].predicates[0].actual, None);
        let error = Policy {
            on_empty: EmptyPolicy::Deny,
            on_missing_input: MissingInput::Error,
            gates: vec![gate],
        };
        let err = evaluate(&error, &i).unwrap_err();
        assert!(err.0.contains("quota_used"));
    }

    #[test]
    fn thresholds_are_caller_data() {
        // The same predicate shape, two different caller-chosen
        // thresholds, opposite verdicts — the number lives in the
        // policy data, nowhere else.
        let i = inputs(&[("quota_used", json!(39))]);
        let mk = |cap: u64| {
            policy(vec![Gate {
                name: "QUOTA".to_string(),
                predicates: vec![pred("quota_used", Op::Le, Some(json!(cap)))],
            }])
        };
        assert_eq!(evaluate(&mk(40), &i).unwrap().verdict, Verdict::Allow);
        assert_eq!(evaluate(&mk(38), &i).unwrap().verdict, Verdict::Deny);
    }

    #[test]
    fn ops_matrix() {
        let i = inputs(&[
            ("n", json!(5)),
            ("s", json!("cute-city")),
            ("b", json!(true)),
            ("tags", json!(["trike", "cargo"])),
            ("nothing", Value::Null),
        ]);
        let one = |p: Predicate| {
            let pol = policy(vec![Gate {
                name: "G".to_string(),
                predicates: vec![p],
            }]);
            evaluate(&pol, &i).unwrap().trace[0].predicates[0].outcome
        };
        use PredicateOutcome::*;
        assert_eq!(one(pred("n", Op::Lt, Some(json!(6)))), Passed);
        assert_eq!(one(pred("n", Op::Le, Some(json!(5)))), Passed);
        assert_eq!(one(pred("n", Op::Gt, Some(json!(5)))), Failed);
        assert_eq!(one(pred("n", Op::Ge, Some(json!(5)))), Passed);
        assert_eq!(one(pred("s", Op::Eq, Some(json!("cute-city")))), Passed);
        assert_eq!(one(pred("s", Op::Ne, Some(json!("cute-city")))), Failed);
        assert_eq!(
            one(pred("s", Op::In, Some(json!(["x", "cute-city"])))),
            Passed
        );
        assert_eq!(one(pred("s", Op::Contains, Some(json!("city")))), Passed);
        assert_eq!(
            one(pred("tags", Op::Contains, Some(json!("cargo")))),
            Passed
        );
        assert_eq!(one(pred("tags", Op::Contains, Some(json!("nope")))), Failed);
        assert_eq!(one(pred("nothing", Op::Exists, None)), Passed);
        assert_eq!(one(pred("absent", Op::Exists, None)), Failed);
        assert_eq!(one(pred("b", Op::IsTrue, None)), Passed);
        // Type mismatches are recorded, not coerced.
        assert_eq!(one(pred("s", Op::Lt, Some(json!(3)))), TypeMismatch);
        assert_eq!(one(pred("n", Op::IsTrue, None)), TypeMismatch);
        assert_eq!(one(pred("tags", Op::Contains, Some(json!(3)))), Failed);
        // Malformed predicates are recorded, not reinterpreted.
        assert_eq!(one(pred("n", Op::Lt, None)), InvalidPredicate);
        assert_eq!(
            one(pred("b", Op::IsTrue, Some(json!(true)))),
            InvalidPredicate
        );
        assert_eq!(
            one(pred("s", Op::In, Some(json!("cute-city")))),
            InvalidPredicate
        );
    }

    #[test]
    fn all_gates_pass_allows() {
        let p = three_gate_policy();
        let i = inputs(&[
            ("authenticated", json!(true)),
            ("quota_used", json!(40)),
            ("quota_window_open", json!(true)),
            ("seal_ok", json!(true)),
        ]);
        let ev = evaluate(&p, &i).unwrap();
        assert_eq!(ev.verdict, Verdict::Allow);
        assert_eq!(ev.failed_gate, None);
        assert!(ev.trace.iter().all(|g| g.outcome == GateOutcome::Passed));
    }
}

#[cfg(all(test, feature = "organelle"))]
mod organelle_tests {
    use super::*;
    use organelle_host::Host;

    #[test]
    fn evaluate_via_host() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let out = h
            .call(
                &ctx,
                "pg",
                "evaluate",
                serde_json::json!({
                    "policy": {
                        "on_empty": "deny",
                        "on_missing_input": "fail",
                        "gates": [{
                            "name": "QUOTA",
                            "predicates": [
                                {"input": "quota_used", "op": "le", "threshold": 40}
                            ]
                        }]
                    },
                    "inputs": {"quota_used": 41}
                }),
            )
            .unwrap()
            .output;
        assert_eq!(out["verdict"], serde_json::json!("deny"));
        assert_eq!(out["failed_gate"], serde_json::json!("QUOTA"));
        assert_eq!(
            out["trace"][0]["predicates"][0]["actual"],
            serde_json::json!(41)
        );
        assert_eq!(
            out["trace"][0]["predicates"][0]["threshold"],
            serde_json::json!(40)
        );
        assert_eq!(out["trace_sha256"].as_str().unwrap().len(), 64);
    }

    #[test]
    fn policy_missing_behaviour_fields_rejected() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let err = h
            .call(
                &ctx,
                "pg",
                "evaluate",
                serde_json::json!({
                    "policy": {"gates": []},
                    "inputs": {}
                }),
            )
            .unwrap_err();
        assert_eq!(err.verdict, organelle_host::CallVerdict::Rejected);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
