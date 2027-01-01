//! Ternary-plus values: Known, or NotKnown with a distinguished kind.
//!
//! W6 extends the W3 `Val` (Known / Unknown) with the three-way split the
//! programme doctrine requires: **false vs unknown vs unobserved** are
//! three different epistemic states and are never collapsed into one
//! another, through any computation.
//!
//! - [`NotKnownKind::False`]: the claim that a value exists here was
//!   checked and is false. The thing was looked for and is known not to
//!   exist, or a claimed value was refuted. The absence itself is
//!   knowledge. (Also used when an operation is mathematically undefined
//!   on Known inputs, e.g. division by zero: the result is known not to
//!   exist.)
//! - [`NotKnownKind::Unknown`]: looked — or the value is in principle
//!   knowable — but no value is on record. The canonical "we don't know".
//! - [`NotKnownKind::Unobserved`]: no observation was ever attempted. The
//!   question was never asked; there is no measurement, no source, no
//!   attempt on record.
//!
//! Propagation rules (enforced by code, tested in `tests/`):
//! 1. Any arithmetic op with a NotKnown operand yields NotKnown. There is
//!    no default, no zero-fill, no imputation — including no rescue by a
//!    zero weight or a zero factor: `0 * NotKnown = NotKnown`.
//! 2. When two NotKnown values combine, the kind follows the precedence
//!    False > Unknown > Unobserved (strongest epistemic claim wins) and
//!    the reasons concatenate, so no provenance is lost. The precedence
//!    is the declaration order of [`NotKnownKind`]; `Ord` implements it.
//! 3. A NotKnown kind survives arbitrarily long op chains unchanged: a
//!    False input through ten ops is still False at the output.
//! 4. `Known(0)` and `NotKnown(False)` are different things and stay
//!    different: an observed zero computes; a known-absent input
//!    poisons. Collapsing them would manufacture certainty.
//!
//! The operational difference between the kinds is what to do next — see
//! [`NotKnownKind::suggested_action`]. The kinds exist so that a missing
//! input tells the next agent whether to re-source, to observe, or to
//! stop looking.

use serde::{Deserialize, Serialize};

/// Provenance state of an input value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Measured or verified from a stated source.
    Proven,
    /// Asserted in a source document but not verified.
    Claimed,
    /// Not known; must propagate as unknown.
    Unknown,
    /// Checked and refuted: the claim that a value exists here is false.
    Refuted,
    /// No observation was ever attempted.
    Unobserved,
    /// A decision, stated explicitly (weights, thresholds, caps). Decisions
    /// are inputs like any other, but labelled as decisions, never as data.
    Decision,
}

/// Where an input value came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Provenance {
    /// State of the value.
    pub state: State,
    /// Source: file path, table+query, or decision record. Never empty.
    pub source: String,
    /// Human-readable detail (what was measured / decided, and how).
    pub detail: String,
}

// Wave124: provenance deserialization enforces its own contract —
// source never empty/canonical, no unknown fields.
impl<'de> Deserialize<'de> for Provenance {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            state: State,
            source: String,
            detail: String,
        }
        let raw = Raw::deserialize(d)?;
        let invisible = |c: char| {
            matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
                | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
        };
        if raw.source.trim() != raw.source
            || raw.source.trim().is_empty()
            || raw.source.chars().count() > 4096
            || raw.source.chars().any(|c| c.is_control() || invisible(c))
            || raw.detail.chars().count() > 100_000
            || raw
                .detail
                .chars()
                .any(|c| (c.is_control() && c != '\n' && c != '\t') || invisible(c))
        {
            return Err(serde::de::Error::custom(
                "provenance source/detail must be canonical and bounded",
            ));
        }
        Ok(Provenance {
            state: raw.state,
            source: raw.source,
            detail: raw.detail,
        })
    }
}

/// The kind of a NotKnown value.
///
/// Declaration order IS the propagation precedence: `Unobserved <
/// Unknown < False`. When two NotKnown values combine, the greater kind
/// wins (strongest epistemic claim) and the reasons concatenate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotKnownKind {
    /// No observation was ever attempted. Weakest claim.
    Unobserved,
    /// Looked, no value on record.
    Unknown,
    /// Checked and false: the value is known not to exist. Strongest claim.
    False,
}

impl NotKnownKind {
    /// What the next agent should do about a value of this kind. The
    /// kinds exist for this: they are action labels, not decoration.
    pub fn suggested_action(&self) -> &'static str {
        match self {
            NotKnownKind::False => {
                "Do not re-source: the refutation is the record. Revisit only if the refutation itself is challenged."
            }
            NotKnownKind::Unknown => {
                "Source it: a value is in principle knowable; check the stated source."
            }
            NotKnownKind::Unobserved => {
                "Observe it: no measurement has been attempted; make one or record why not."
            }
        }
    }
}

/// A value in the algebra: known with a unit, or not known with a
/// distinguished kind and a reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Val {
    Known {
        value: f64,
        /// Unit, never a bare number (algebra-primitives rule).
        unit: String,
    },
    NotKnown {
        /// Which kind of not-known: false / unknown / unobserved.
        absence: NotKnownKind,
        /// Why it is not known (e.g. "no observed fare on record").
        reason: String,
    },
}

/// Wave124: concatenated reasons are capped so op chains cannot
/// grow provenance without bound.
fn cap_reason(s: &str) -> String {
    if s.chars().count() <= 4096 {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(4093).collect();
        out.push_str("...");
        out
    }
}

impl Val {
    pub fn known(value: f64, unit: &str) -> Val {
        Val::Known {
            value,
            unit: unit.to_string(),
        }
    }

    pub fn not_known(kind: NotKnownKind, reason: &str) -> Val {
        Val::NotKnown {
            absence: kind,
            reason: reason.to_string(),
        }
    }

    /// Plain "unknown": looked, no value on record.
    pub fn unknown(reason: &str) -> Val {
        Val::not_known(NotKnownKind::Unknown, reason)
    }

    /// Known-not: the value was checked and is false / does not exist.
    pub fn false_value(reason: &str) -> Val {
        Val::not_known(NotKnownKind::False, reason)
    }

    /// Never observed: no measurement was ever attempted.
    pub fn unobserved(reason: &str) -> Val {
        Val::not_known(NotKnownKind::Unobserved, reason)
    }

    pub fn is_known(&self) -> bool {
        matches!(self, Val::Known { .. })
    }

    pub fn is_not_known(&self) -> bool {
        !self.is_known()
    }

    pub fn value(&self) -> Option<f64> {
        match self {
            Val::Known { value, .. } => Some(*value),
            Val::NotKnown { .. } => None,
        }
    }

    pub fn unit(&self) -> Option<&str> {
        match self {
            Val::Known { unit, .. } => Some(unit),
            Val::NotKnown { .. } => None,
        }
    }

    /// The kind of not-known, or `None` for a Known value.
    pub fn kind(&self) -> Option<NotKnownKind> {
        match self {
            Val::Known { .. } => None,
            Val::NotKnown { absence, .. } => Some(*absence),
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Val::Known { .. } => None,
            Val::NotKnown { reason, .. } => Some(reason),
        }
    }

    /// Combine two values with a binary op; NotKnown propagates.
    /// Two NotKnown values combine by precedence (False > Unknown >
    /// Unobserved) with concatenated reasons — no provenance is lost.
    fn combine(&self, other: &Val, op: fn(f64, f64) -> f64, unit: &str) -> Val {
        match (self, other) {
            (Val::Known { value: a, .. }, Val::Known { value: b, .. }) => {
                // Wave124: a manufactured non-finite Known operand
                // must not compute into a Known (min(inf, cap)).
                if !a.is_finite() || !b.is_finite() {
                    return Val::false_value("non-finite Known operand");
                }
                // Wave57: overflow to inf/NaN serializes as JSON null —
                // a Known value must never silently become null. Like
                // division by zero, the result is known not to exist
                // as a finite Known value.
                let r = op(*a, *b);
                if r.is_finite() {
                    Val::known(r, unit)
                } else {
                    Val::false_value("arithmetic overflow: result is not finite")
                }
            }
            (
                Val::NotKnown {
                    absence: k1,
                    reason: r1,
                },
                Val::NotKnown {
                    absence: k2,
                    reason: r2,
                },
            ) => Val::not_known((*k1).max(*k2), &cap_reason(&format!("{r1}; {r2}"))),
            (v @ Val::NotKnown { .. }, _) | (_, v @ Val::NotKnown { .. }) => v.clone(),
        }
    }

    pub fn add(&self, other: &Val, unit: &str) -> Val {
        self.combine(other, |a, b| a + b, unit)
    }

    pub fn sub(&self, other: &Val, unit: &str) -> Val {
        self.combine(other, |a, b| a - b, unit)
    }

    pub fn mul(&self, other: &Val, unit: &str) -> Val {
        self.combine(other, |a, b| a * b, unit)
    }

    /// Division; division by zero yields NotKnown(False) — the result is
    /// known not to exist, not unknown — and division by a NotKnown
    /// propagates that kind. Never inf, never a panic.
    pub fn div(&self, other: &Val, unit: &str) -> Val {
        match (self, other) {
            (Val::Known { value: a, .. }, Val::Known { value: b, .. }) => {
                if !a.is_finite() || !b.is_finite() {
                    Val::false_value("non-finite Known operand")
                } else if *b == 0.0 {
                    Val::false_value("division by zero")
                } else if (a / b).is_finite() {
                    Val::known(a / b, unit)
                } else {
                    Val::false_value("arithmetic overflow: result is not finite")
                }
            }
            (
                Val::NotKnown {
                    absence: k1,
                    reason: r1,
                },
                Val::NotKnown {
                    absence: k2,
                    reason: r2,
                },
            ) => Val::not_known((*k1).max(*k2), &cap_reason(&format!("{r1}; {r2}"))),
            (v @ Val::NotKnown { .. }, _) | (_, v @ Val::NotKnown { .. }) => v.clone(),
        }
    }

    /// min(self, cap); NotKnown propagates.
    pub fn min_with(&self, cap: &Val, unit: &str) -> Val {
        self.combine(cap, f64::min, unit)
    }

    /// Scale by a known scalar (for weights); NotKnown propagates —
    /// including a zero scale: `0 * NotKnown = NotKnown`, never 0.
    pub fn scale(&self, w: f64, unit: &str) -> Val {
        match self {
            Val::Known { value, .. } => {
                if !value.is_finite() || !w.is_finite() {
                    return Val::false_value("non-finite Known operand");
                }
                let r = value * w;
                if r.is_finite() {
                    Val::known(r, unit)
                } else {
                    Val::false_value("arithmetic overflow: result is not finite")
                }
            }
            v @ Val::NotKnown { .. } => v.clone(),
        }
    }
}

/// A named input to a formula, with its value and provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub name: String,
    pub val: Val,
    pub provenance: Provenance,
}

impl Input {
    pub fn known(name: &str, value: f64, unit: &str, provenance: Provenance) -> Input {
        Input {
            name: name.to_string(),
            val: Val::known(value, unit),
            provenance,
        }
    }

    pub fn not_known(
        name: &str,
        kind: NotKnownKind,
        reason: &str,
        provenance: Provenance,
    ) -> Input {
        Input {
            name: name.to_string(),
            val: Val::not_known(kind, reason),
            provenance,
        }
    }

    pub fn unknown(name: &str, reason: &str, provenance: Provenance) -> Input {
        Input::not_known(name, NotKnownKind::Unknown, reason, provenance)
    }

    pub fn false_value(name: &str, reason: &str, provenance: Provenance) -> Input {
        Input::not_known(name, NotKnownKind::False, reason, provenance)
    }

    pub fn unobserved(name: &str, reason: &str, provenance: Provenance) -> Input {
        Input::not_known(name, NotKnownKind::Unobserved, reason, provenance)
    }
}

/// A computed formula output with full provenance. The `id` is the sha256
/// of the canonical JSON of this struct with `id` removed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Computation {
    /// Formula name from algebra-primitives.json.
    pub formula: String,
    /// Schema version of the definition file.
    pub formula_version: String,
    /// The formula as written in the definition file.
    pub form: String,
    /// What the computation applies to.
    pub applies_to: String,
    /// Scenario label (e.g. "contains_link exposure", "base viability").
    pub scenario: String,
    /// All inputs with values + provenance.
    pub inputs: Vec<Input>,
    /// The output value (Known or NotKnown).
    pub output: Val,
    /// Named derived values (e.g. band, break-even, capped total).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived: Vec<Derived>,
    /// Stable id (sha256 of canonical JSON, id field excluded).
    pub id: String,
}

/// A named derived value attached to a computation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derived {
    pub name: String,
    pub val: Val,
    /// How it was derived (rule / threshold / cap, with its own provenance).
    pub note: String,
}

impl Computation {
    /// Finalise: compute the stable id over the content (id excluded).
    pub fn finalise(mut self) -> Computation {
        self.id = String::new();
        let v = serde_json::to_value(&self).expect("Computation serialises");
        let mut obj = v.as_object().cloned().expect("Computation is an object");
        obj.remove("id");
        // Wave124: -0.0 and 0.0 are the same computation; normalize
        // signed zero before hashing so identity does not split.
        fn norm_zero(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Number(n) => {
                    if n.as_f64() == Some(0.0) {
                        *v = serde_json::json!(0.0);
                    }
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(norm_zero),
                serde_json::Value::Object(o) => o.values_mut().for_each(norm_zero),
                _ => {}
            }
        }
        let mut root = serde_json::Value::Object(obj);
        norm_zero(&mut root);
        let canon = serde_json::to_string(&root).expect("canonical JSON");
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(canon.as_bytes());
        self.id = format!("{:x}", h.finalize());
        self
    }
}
