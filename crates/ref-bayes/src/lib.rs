//! ref-bayes (codon `by`) — exact port of
//! remote-migrations/diogenes/ALGOS/bayes_update.py
//! (batch4 lane Q). ReadOnly, Proven.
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
pub fn bayes_marginal(
    prior: f64,
    likelihood: f64,
    false_positive: f64,
) -> Result<f64, OrganelleError> {
    if ![prior, likelihood, false_positive]
        .iter()
        .all(|x| (0.0..=1.0).contains(x))
    {
        return Err(err("probabilities must be in [0,1]"));
    }
    Ok(likelihood * prior + false_positive * (1.0 - prior) + 0.0)
}
pub fn bayes_update(prior: f64, likelihood: f64, marginal: f64) -> Result<f64, OrganelleError> {
    if ![prior, likelihood].iter().all(|x| (0.0..=1.0).contains(x)) {
        return Err(err("probabilities must be in [0,1]"));
    }
    if !(marginal > 0.0 && marginal <= 1.0) {
        return Err(err("P(E) must be in (0,1]"));
    }
    // Divide the smaller factor first: prior*likelihood can underflow
    // to 0 while the posterior is well inside f64 range. A few ulps
    // above 1 is boundary rounding (0.1*0.1/0.01), not inconsistency.
    let (a, b) = if prior <= likelihood {
        (prior, likelihood)
    } else {
        (likelihood, prior)
    };
    let out = (a / marginal) * b;
    if out.is_finite() && out <= 1.0 + 4.0 * f64::EPSILON {
        Ok(out.min(1.0) + 0.0)
    } else {
        Err(err("inconsistent probabilities: posterior > 1"))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "marginal" => {
            check_keys(input, &["prior", "likelihood", "false_positive"])?;
            Ok(serde_json::json!({"marginal": bayes_marginal(
            num(input, "prior")?, num(input, "likelihood")?,
            num(input, "false_positive")?)?}))
        }
        "update" => {
            check_keys(input, &["prior", "likelihood", "marginal"])?;
            Ok(serde_json::json!({"posterior": bayes_update(
            num(input, "prior")?, num(input, "likelihood")?,
            num(input, "marginal")?)?}))
        }
        "posterior" => {
            check_keys(input, &["prior", "likelihood", "false_positive"])?;
            let (p, l) = (num(input, "prior")?, num(input, "likelihood")?);
            let fp = num(input, "false_positive")?;
            let m = bayes_marginal(p, l, fp)?;
            // Marginal underflow/subnormal (wave64): true P(E) > 0 when
            // p,l > 0, but f64 m is 0 or has lost relative precision.
            // Posterior from the log ratio of the two terms instead.
            let posterior = if m < f64::MIN_POSITIVE && p > 0.0 && l > 0.0 {
                if fp == 0.0 || p >= 1.0 {
                    1.0
                } else {
                    let lr = fp.ln() + (1.0 - p).ln() - l.ln() - p.ln();
                    if lr >= 0.0 {
                        let e = (-lr).exp();
                        e / (1.0 + e)
                    } else {
                        1.0 / (1.0 + lr.exp())
                    }
                }
            } else {
                bayes_update(p, l, m)?
            };
            Ok(serde_json::json!({"posterior": posterior, "marginal": m}))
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
        name: "bayes".to_string(),
        codon: "by".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Bayesian update organelle (ALGOS bayes_update.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "marginal".to_string(),
                description: "P(E) = likelihood*prior + false_positive*(1-prior)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prior","likelihood","false_positive"],"properties":{"prior":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"likelihood":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"false_positive":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "Posterior = prior*likelihood/marginal".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prior","likelihood","marginal"],"properties":{"prior":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"likelihood":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"marginal":{"type":"number","minimum":0,"maximum":1,"description":"finite in (0,1]; posterior > 1 rejected as inconsistent (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "posterior".to_string(),
                description: "Composition: marginal then update in one call".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prior","likelihood","false_positive"],"properties":{"prior":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"likelihood":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"},"false_positive":{"type":"number","minimum":0,"maximum":1,"description":"finite probability in [0,1] (handler-enforced)"}}}),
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
