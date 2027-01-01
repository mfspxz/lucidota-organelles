//! ref-bayes-claim (codon `bc`) — exact port of
//! remote-migrations/diogenes/ALGOS/bayes_claim_kernel.py
//! (batch5 lane R). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave134: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
/// Wave134: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave134: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value.
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v, "point")?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

pub fn update_hypothesis(posterior_in: f64, lr: f64) -> Result<f64, OrganelleError> {
    if !(0.0..=1.0).contains(&posterior_in) {
        return Err(err("posterior must be in [0,1]"));
    }
    if !lr.is_finite() || lr < 0.0 {
        return Err(err("likelihood_ratio must be finite and non-negative"));
    }
    let p = posterior_in;
    let posterior = if p == 0.0 || lr == 0.0 {
        0.0
    } else if p == 1.0 {
        1.0
    } else {
        // Log-odds form: odds overflow to inf/inf = NaN for huge lr / p near 1.
        let lo = (p / (1.0 - p)).ln() + lr.ln();
        if lo >= 0.0 {
            1.0 / (1.0 + (-lo).exp())
        } else {
            lo.exp() / (1.0 + lo.exp())
        }
    };
    if posterior.is_finite() {
        Ok(posterior.clamp(0.0, 1.0))
    } else {
        Err(err("posterior not finite"))
    }
}
/// Wave98: canonical identity — non-blank, unpadded, bounded, and no
/// control/invisible/bidi characters (lookalikes evaded duplicate checks).
fn identity(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.trim().is_empty()
            && s.trim() == *s
            && s.chars().count() <= 4096
            && !s.chars().any(|c| c.is_control() || is_invisible(c))
    })
}
/// Wave134: missing vs null vs mistyped vs non-canonical identity.
fn req_identity<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    identity(v).ok_or_else(|| {
        err(format!(
            "{key}: expected canonical string (<=4096 chars, no invisibles), got {}",
            shape(v)
        ))
    })
}
fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "update" => {
            check_keys(
                input,
                &[
                    "id",
                    "posterior",
                    "evidence_id",
                    "likelihood_ratio",
                    "evidence_ids",
                ],
            )?;
            // Padded identities refused (wave65): " ev1 " evaded the
            // exact-string duplicate check and applied evidence twice.
            let id = req_identity(input, "id")?;
            let post = num(input, "posterior")?;
            let ev = req_identity(input, "evidence_id")?;
            let lr = num(input, "likelihood_ratio")?;
            let mut ids: Vec<Value> = match input.get("evidence_ids") {
                None => Vec::new(),
                Some(v) => v.as_array().cloned().ok_or_else(|| {
                    err(format!("evidence_ids: expected array, got {}", shape(v)))
                })?,
            };
            if ids.len() > 100_000 {
                return Err(err("evidence_ids capped at 100000"));
            }
            // Hash set, not a Vec scan: the duplicate check was O(n^2)
            // (100001 ids took ~70s).
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for (i, v) in ids.iter().enumerate() {
                let s = identity(v).ok_or_else(|| {
                    err(format!(
                        "evidence_ids[{i}]: expected canonical string, got {}",
                        shape(v)
                    ))
                })?;
                if !seen.insert(s) {
                    return Err(err("evidence_ids must be unique"));
                }
            }
            if seen.contains(&ev) {
                return Err(err("evidence_id already applied"));
            }
            ids.push(Value::String(ev.to_string()));
            Ok(serde_json::json!({"id": id, "prior": post + 0.0,
                "posterior": update_hypothesis(post, lr)?, "evidence_ids": ids}))
        }
        "llr" => {
            check_keys(input, &["claim_id"])?;
            // Wave134: claim_id was never validated (missing/mistyped
            // masked by the always-rejected llr path).
            let _ = req_identity(input, "claim_id")?;
            Err(err(
                "claim-specific likelihood models must be supplied by caller",
            ))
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
        name: "bayes-claim".to_string(),
        codon: "bc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Bayes claim kernel organelle (ALGOS bayes_claim_kernel.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "update".to_string(),
                description: "Odds-form posterior update appending evidence id".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["id","posterior","evidence_id","likelihood_ratio"],"properties":{"id":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity: non-blank, unpadded, no control/invisible characters (handler-enforced)"},"posterior":{"type":"number","minimum":0,"maximum":1,"description":"finite, in [0,1] (handler-enforced)"},"evidence_id":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity, not already in evidence_ids (handler-enforced)"},"likelihood_ratio":{"type":"number","minimum":0,"description":"finite >= 0 (handler-enforced)"},"evidence_ids":{"type":"array","maxItems":100000,"description":"unique canonical ids (handler-enforced)","items":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity (handler-enforced)"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "llr".to_string(),
                description: "Claim-specific LLR: NotImplemented in source, always rejected"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["claim_id"],"properties":{"claim_id":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity (handler-enforced)"}}}),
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
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
