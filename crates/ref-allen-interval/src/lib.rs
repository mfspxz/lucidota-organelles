//! ref-allen-interval (codon `al`) — Allen's interval algebra (1983):
//! the 13 jointly-exhaustive relations between proper intervals, plus
//! exact composition. Composition is computed, not table-copied: enumerate
//! every endpoint order-type over ranks 0..6 with a1<a2, b1<b2, c1<c2
//! satisfying A r1 B and B r2 C, collect the realizable A-C relations.
//! Acquired wave4 cap306 from unmapped `algo:4a-allen-s-interval-algebra-1983`.
//! Fail-closed on degenerate (start>=end) or non-finite intervals.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave129: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave129: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{what}: object required, got {}", type_name(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!(
            "unknown field {} ({})",
            echo(k),
            type_name(&obj[k])
        )));
    }
    Ok(())
}

pub const RELATIONS: [&str; 13] = [
    "before",
    "meets",
    "overlaps",
    "starts",
    "during",
    "finishes",
    "equals",
    "finished_by",
    "contains",
    "started_by",
    "overlapped_by",
    "met_by",
    "after",
];
pub fn inverse(r: &str) -> Option<&'static str> {
    Some(match r {
        "before" => "after",
        "after" => "before",
        "meets" => "met_by",
        "met_by" => "meets",
        "overlaps" => "overlapped_by",
        "overlapped_by" => "overlaps",
        "starts" => "started_by",
        "started_by" => "starts",
        "during" => "contains",
        "contains" => "during",
        "finishes" => "finished_by",
        "finished_by" => "finishes",
        "equals" => "equals",
        _ => return None,
    })
}
/// Relation of A=[a1,a2] to B=[b1,b2]; proper intervals only.
pub fn relate(a: (f64, f64), b: (f64, f64)) -> Result<&'static str, OrganelleError> {
    // Wave165: errors name which interval/endpoint is at fault.
    for (name, (s, e)) in [("a", a), ("b", b)] {
        if !s.is_finite() {
            return Err(err(format!("relate: {name} start must be finite")));
        }
        if !e.is_finite() {
            return Err(err(format!("relate: {name} end must be finite")));
        }
        if s >= e {
            return Err(err(format!(
                "relate: {name} must be a proper interval (start<end)"
            )));
        }
    }
    let (a1, a2, b1, b2) = (a.0, a.1, b.0, b.1);
    Ok(if a2 < b1 {
        "before"
    } else if a2 == b1 {
        "meets"
    } else if b2 < a1 {
        "after"
    } else if b2 == a1 {
        "met_by"
    } else if a1 == b1 && a2 == b2 {
        "equals"
    } else if a1 == b1 && a2 < b2 {
        "starts"
    } else if a1 == b1 {
        "started_by"
    } else if a2 == b2 && a1 > b1 {
        "finishes"
    } else if a2 == b2 {
        "finished_by"
    } else if a1 > b1 && a2 < b2 {
        "during"
    } else if a1 < b1 && a2 > b2 {
        "contains"
    } else if a1 < b1 && a2 > b1 && a2 < b2 {
        "overlaps"
    } else {
        "overlapped_by"
    })
}
pub fn compose(r1: &str, r2: &str) -> Result<Vec<&'static str>, OrganelleError> {
    // Wave129: schema maxLength counts chars; byte length rejected
    // short multibyte names as "too long" instead of unknown.
    // Wave165: errors name which field is at fault; padded names
    // echo masked, not raw.
    for (field, r) in [("first", r1), ("second", r2)] {
        if r.chars().count() > 64 {
            return Err(err(format!("compose: {field} relation name too long")));
        }
        if !RELATIONS.contains(&r) {
            return Err(err(format!(
                "compose: unknown relation ({field}) {}",
                echo(&r.replace(' ', "?"))
            )));
        }
    }
    let mut out = BTreeSet::new();
    // Every Allen order-type is realizable with endpoint ranks in 0..6.
    for a1 in 0..6 {
        for a2 in 0..6 {
            if a1 >= a2 {
                continue;
            }
            for b1 in 0..6 {
                for b2 in 0..6 {
                    if b1 >= b2 {
                        continue;
                    }
                    if relate((a1 as f64, a2 as f64), (b1 as f64, b2 as f64)).unwrap() != r1 {
                        continue;
                    }
                    for c1 in 0..6 {
                        for c2 in 0..6 {
                            if c1 >= c2 {
                                continue;
                            }
                            if relate((b1 as f64, b2 as f64), (c1 as f64, c2 as f64)).unwrap() == r2
                            {
                                out.insert(
                                    relate((a1 as f64, a2 as f64), (c1 as f64, c2 as f64)).unwrap(),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    // Canonical Allen order, not alphabetical.
    Ok(RELATIONS
        .iter()
        .filter(|r| out.contains(**r))
        .copied()
        .collect())
}
fn interval(v: &Value, key: &str) -> Result<(f64, f64), OrganelleError> {
    let iv = field(v, key)?;
    let a = iv.as_array().ok_or_else(|| {
        err(format!(
            "{key}: [start,end] required, got {}",
            type_name(iv)
        ))
    })?;
    if a.len() != 2 {
        return Err(err(format!(
            "{key}: [start,end] required, got {} elements",
            a.len()
        )));
    }
    let endpoint = |v: &Value, i: usize| -> Result<f64, OrganelleError> {
        // Integers beyond 2^53 are not exactly representable as f64;
        // rounding could silently change the relation. Fail closed.
        const MAX_EXACT: u64 = 1 << 53;
        if let Some(u) = v.as_u64() {
            if u > MAX_EXACT {
                return Err(err(format!("{key}[{i}]: integer beyond exact f64 range")));
            }
        } else if let Some(s) = v.as_i64() {
            if s.unsigned_abs() > MAX_EXACT {
                return Err(err(format!("{key}[{i}]: integer beyond exact f64 range")));
            }
        }
        if v.is_null() {
            return Err(err(format!("{key}[{i}]: null not allowed")));
        }
        v.as_f64().ok_or_else(|| {
            err(format!(
                "{key}[{i}]: numeric required, got {}",
                type_name(v)
            ))
        })
    };
    Ok((endpoint(&a[0], 0)?, endpoint(&a[1], 1)?))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave62: unknown op was masked by the shape check; unknown fields
    // were silently ignored.
    match op {
        "relate" => {
            check_fields(input, &["a", "b"], "input")?;
            let r = relate(interval(input, "a")?, interval(input, "b")?)?;
            Ok(serde_json::json!({"relation":r,"inverse":inverse(r).unwrap()}))
        }
        "compose" => {
            check_fields(input, &["first", "second"], "input")?;
            let first = field(input, "first")?;
            let r1 = first
                .as_str()
                .ok_or_else(|| err(format!("first: string required, got {}", type_name(first))))?;
            let second = field(input, "second")?;
            let r2 = second.as_str().ok_or_else(|| {
                err(format!(
                    "second: string required, got {}",
                    type_name(second)
                ))
            })?;
            Ok(serde_json::json!({"first":r1,"second":r2,"possible":compose(r1,r2)?}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "allen-interval".to_string(),
        codon: "al".to_string(),
        version: "1.0.0".to_string(),
        description: "Allen interval algebra: 13 relations + exact composition; strict canonical input handling".to_string(),
        contracts: vec![
            Contract {
                op: "relate".to_string(),
                description: "Relation of interval a to interval b; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"b":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "compose".to_string(),
                description:
                    "Possible relations for first then second (exact order-type enumeration); strict canonical input handling"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["first","second"],"properties":{"first":{"type":"string","maxLength":64,"enum":RELATIONS},"second":{"type":"string","maxLength":64,"enum":RELATIONS}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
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
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn all_thirteen() {
        let b = (10.0, 20.0);
        for (a, r) in [
            ((0.0, 5.0), "before"),
            ((0.0, 10.0), "meets"),
            ((5.0, 15.0), "overlaps"),
            ((10.0, 15.0), "starts"),
            ((12.0, 18.0), "during"),
            ((15.0, 20.0), "finishes"),
            ((10.0, 20.0), "equals"),
            ((5.0, 20.0), "finished_by"),
            ((5.0, 25.0), "contains"),
            ((10.0, 25.0), "started_by"),
            ((15.0, 25.0), "overlapped_by"),
            ((20.0, 30.0), "met_by"),
            ((25.0, 30.0), "after"),
        ] {
            assert_eq!(relate(a, b).unwrap(), r);
            assert_eq!(relate(b, a).unwrap(), inverse(r).unwrap());
        }
    }
    #[test]
    fn compose_known_table_entries() {
        assert_eq!(compose("before", "before").unwrap(), vec!["before"]);
        assert_eq!(compose("meets", "meets").unwrap(), vec!["before"]);
        assert_eq!(
            compose("overlaps", "overlaps").unwrap(),
            vec!["before", "meets", "overlaps"]
        );
        assert_eq!(compose("during", "during").unwrap(), vec!["during"]);
        assert_eq!(compose("before", "after").unwrap().len(), 13);
    }
    #[test]
    fn compose_equals_is_identity() {
        for r in RELATIONS {
            assert_eq!(compose("equals", r).unwrap(), vec![r]);
            assert_eq!(compose(r, "equals").unwrap(), vec![r]);
        }
    }
    #[test]
    fn compose_never_empty_and_inverse_symmetric() {
        for r1 in RELATIONS {
            for r2 in RELATIONS {
                let c = compose(r1, r2).unwrap();
                assert!(!c.is_empty(), "{r1} {r2}");
                let inv: Vec<&str> = compose(inverse(r2).unwrap(), inverse(r1).unwrap())
                    .unwrap()
                    .iter()
                    .map(|r| inverse(r).unwrap())
                    .collect();
                assert_eq!(c.len(), inv.len(), "{r1} {r2}");
                for r in &c {
                    assert!(inv.contains(r));
                }
            }
        }
    }
    #[test]
    fn fail_closed() {
        assert!(relate((5.0, 5.0), (0.0, 1.0)).is_err());
        assert!(relate((6.0, 5.0), (0.0, 1.0)).is_err());
        assert!(relate((f64::NAN, 5.0), (0.0, 1.0)).is_err());
        assert!(compose("bogus", "before").is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
