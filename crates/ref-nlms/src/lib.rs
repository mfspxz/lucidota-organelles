//! ref-nlms (codon `nl`) — exact port of
//! remote-migrations/diogenes/ALGOS/nlms.py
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
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    // Wave137: field name + element index+type in errors.
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected number array, got {}", shape(v))))?;
    if a.len() > 1_000_000 {
        return Err(err("dimension capped at 1000000"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                    || x.as_i64().is_some_and(|n| n.unsigned_abs() > (1u64 << 53))
                {
                    err(format!(
                        "{name}[{i}]: integer beyond exact f64 range (2^53)"
                    ))
                } else {
                    err(format!(
                        "{name}[{i}]: expected finite number, got {}",
                        shape(x)
                    ))
                }
            })
        })
        .collect()
}
fn exact_f64(x: &Value) -> Option<f64> {
    // Integers beyond 2^53 in magnitude round through as_f64; reject
    // rather than silently change the caller's value. Compare the
    // integer magnitude before conversion (wave72 lesson).
    if let Some(u) = x.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(i) = x.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    x.as_f64().filter(|f| f.is_finite())
}

#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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

/// Wave137: extended invisible set (variation selectors incl.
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
/// Wave137: name the actual JSON shape; non-object inputs and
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
/// Wave137: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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

fn decompose(x: f64) -> (f64, i32) {
    // x = m * 2^e with |m| in [1, 2); x must be finite and non-zero.
    let bits = x.to_bits();
    let field = ((bits >> 52) & 0x7ff) as i32;
    if field == 0 {
        let (m, e) = decompose(x * 18446744073709551616.0);
        return (m, e - 64);
    }
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1023u64 << 52));
    (m, field - 1023)
}
fn compose(mut m: f64, mut e: i32) -> f64 {
    while e > 0 {
        let step = e.min(512);
        m *= 2f64.powi(step);
        e -= step;
        if !m.is_finite() {
            return m;
        }
    }
    while e < 0 {
        let step = (-e).min(512);
        m /= 2f64.powi(step);
        e += step;
        if m == 0.0 {
            return m;
        }
    }
    m
}

/// Dot product as (mantissa, exponent), exact under cancellation and
/// intermediate overflow: terms are aligned to the largest exponent.
fn scaled_dot(weights: &[f64], x: &[f64]) -> (f64, i32) {
    let terms: Vec<(f64, i32)> = weights
        .iter()
        .zip(x)
        .filter(|(w, xi)| **w != 0.0 && **xi != 0.0)
        .map(|(w, xi)| {
            let (mw, ew) = decompose(*w);
            let (mx, ex) = decompose(*xi);
            (mw * mx, ew + ex)
        })
        .collect();
    if terms.is_empty() {
        return (0.0, 0);
    }
    let emax = terms.iter().map(|t| t.1).max().unwrap();
    let sum: f64 = terms.iter().map(|t| compose(t.0, t.1 - emax)).sum();
    if sum == 0.0 {
        (0.0, 0)
    } else {
        let (m, e) = decompose(sum);
        (m, e + emax)
    }
}
fn scaled_power(x: &[f64], eps: f64) -> (f64, i32) {
    let mut terms: Vec<(f64, i32)> = x
        .iter()
        .filter(|xi| **xi != 0.0)
        .map(|xi| {
            let (m, e) = decompose(*xi);
            (m * m, 2 * e)
        })
        .collect();
    let (me, ee) = decompose(eps);
    terms.push((me, ee));
    let emax = terms.iter().map(|t| t.1).max().unwrap();
    let sum: f64 = terms.iter().map(|t| compose(t.0, t.1 - emax)).sum();
    let (m, e) = decompose(sum);
    (m, e + emax)
}

pub fn predict(weights: &[f64], x: &[f64]) -> f64 {
    // Wave105: exponent-aligned dot; the naive sum overflowed to
    // inf-inf=NaN under cancelling extremes with a finite true sum.
    let (m, e) = scaled_dot(weights, x);
    let p = compose(m, e);
    if p == 0.0 {
        0.0
    } else {
        p
    }
}
fn checked_predict(weights: &[f64], x: &[f64]) -> Result<f64, OrganelleError> {
    if weights.is_empty() || weights.len() != x.len() {
        return Err(err("weights and input must have equal non-zero length"));
    }
    if weights.len() > 1_000_000 {
        return Err(err("dimension capped at 1000000"));
    }
    if weights.iter().chain(x).any(|v| !v.is_finite()) {
        return Err(err("weights and input must be finite"));
    }
    let (m, e) = scaled_dot(weights, x);
    let p = compose(m, e);
    if !p.is_finite() {
        return Err(err("prediction is not finite"));
    }
    Ok(if p == 0.0 { 0.0 } else { p })
}
pub fn update(
    weights: &[f64],
    x: &[f64],
    target: f64,
    mu: f64,
    eps: f64,
) -> Result<(Vec<f64>, f64), OrganelleError> {
    if weights.is_empty() || weights.len() != x.len() {
        return Err(err("weights and input must have equal non-zero length"));
    }
    if !(0.0 < mu && mu < 2.0) {
        return Err(err("mu must be in the interval (0, 2)"));
    }
    if eps <= 0.0 || !eps.is_finite() {
        return Err(err("eps must be positive"));
    }
    if !target.is_finite() {
        return Err(err("target must be finite"));
    }
    if weights.len() > 1_000_000 {
        return Err(err("dimension capped at 1000000"));
    }
    if weights.iter().chain(x).any(|v| !v.is_finite()) {
        return Err(err("weights and input must be finite"));
    }
    // Error in exponent space: prediction may overflow while the
    // error (and the update) stay finite.
    let (pm, pe) = scaled_dot(weights, x);
    let (em, ee) = if pm == 0.0 {
        if target == 0.0 {
            (0.0, 0)
        } else {
            decompose(target)
        }
    } else if target == 0.0 {
        (-pm, pe)
    } else {
        let (tm, te) = decompose(target);
        let emax = te.max(pe);
        let diff = compose(tm, te - emax) - compose(pm, pe - emax);
        if diff == 0.0 {
            (0.0, 0)
        } else {
            let (m, e) = decompose(diff);
            (m, e + emax)
        }
    };
    let error = compose(em, ee);
    if !error.is_finite() {
        return Err(err("update result is not finite"));
    }
    let error = if error == 0.0 { 0.0 } else { error };
    let power: f64 = x.iter().map(|xi| xi * xi).sum::<f64>() + eps;
    let direct: Vec<f64> = weights
        .iter()
        .zip(x)
        .map(|(w, xi)| w + mu * error * xi / power)
        .collect();
    if power.is_finite() && power > 0.0 && direct.iter().all(|w| w.is_finite()) {
        return Ok((direct, error));
    }
    // Power overflowed (or a term did): exponent-space update.
    let (qm, qe) = scaled_power(x, eps);
    let (mm, me) = decompose(mu);
    let next: Vec<f64> = weights
        .iter()
        .zip(x)
        .map(|(w, xi)| {
            if em == 0.0 || *xi == 0.0 {
                *w
            } else {
                let (xm, xe) = decompose(*xi);
                w + compose(mm * em * xm / qm, me + ee + xe - qe)
            }
        })
        .collect();
    if next.iter().any(|w| !w.is_finite()) {
        return Err(err("update result is not finite"));
    }
    Ok((next, error))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "predict" => {
            check_keys(input, &["weights", "x"])?;
            let weights = f64_list(field(input, "weights")?, "weights")?;
            Ok(serde_json::json!({"prediction":
                checked_predict(&weights, &f64_list(field(input, "x")?, "x")?)?}))
        }
        "update" => {
            check_keys(input, &["weights", "x", "target", "mu", "eps"])?;
            let mu = num_or(input, "mu", 0.5)?;
            let eps = num_or(input, "eps", 1e-9)?;
            let target = num(input, "target")?;
            let weights = f64_list(field(input, "weights")?, "weights")?;
            let (w, e) = update(
                &weights,
                &f64_list(field(input, "x")?, "x")?,
                target,
                mu,
                eps,
            )?;
            Ok(serde_json::json!({"weights": w, "error": e}))
        }
        "train" => {
            check_keys(input, &["weights", "samples", "mu", "eps"])?;
            let mu = num_or(input, "mu", 0.5)?;
            let eps = num_or(input, "eps", 1e-9)?;
            let weights = f64_list(field(input, "weights")?, "weights")?;
            let samples_v = field(input, "samples")?;
            let samples = samples_v
                .as_array()
                .ok_or_else(|| err(format!("samples: expected array, got {}", shape(samples_v))))?;
            if samples.len() > 100_000 {
                return Err(err("samples capped at 100000"));
            }
            // Wave105: sample count and dimension were capped
            // separately, total update work was not.
            let mut budget = 10_000_000usize;
            let work = samples.len().saturating_mul(weights.len());
            if work > budget {
                return Err(err("train total work budget exceeded"));
            }
            budget -= work;
            let _ = budget;
            let mut w = weights;
            let mut errors = Vec::new();
            for (i, s) in samples.iter().enumerate() {
                let pair = s.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                    err(format!(
                        "samples[{i}]: expected [x, target] pair, got {}",
                        shape(s)
                    ))
                })?;
                let target = exact_f64(&pair[1]).ok_or_else(|| {
                    err(format!(
                        "samples[{i}].target: expected finite number, got {}",
                        shape(&pair[1])
                    ))
                })?;
                let (nw, e) = update(
                    &w,
                    &f64_list(&pair[0], &format!("samples[{i}].x"))?,
                    target,
                    mu,
                    eps,
                )?;
                w = nw;
                errors.push(e);
            }
            Ok(serde_json::json!({"weights": w, "errors": errors,
                "n_samples": samples.len()}))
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
        name: "nlms".to_string(),
        codon: "nl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference NLMS adaptive filter organelle (ALGOS nlms.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "predict".to_string(),
                description: "Dot product weights . x (equal non-zero lengths required)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights","x"],"additionalProperties":false,"properties":{"weights":{"type":"array","minItems":1,"maxItems":1000000,"description":"equal non-zero length to x; integers beyond 2^53 rejected (handler-enforced)","items":{"type":"number"}},"x":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "One NLMS update; returns next weights and error".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights","x","target"],"additionalProperties":false,"properties":{"weights":{"type":"array","minItems":1,"maxItems":1000000,"description":"equal non-zero length to x; integers beyond 2^53 rejected (handler-enforced)","items":{"type":"number"}},"x":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}},"target":{"type":"number"},"mu":{"type":"number","minimum":0,"maximum":2,"default":0.5,"description":"mu in (0, 2) exclusive (handler-enforced)"},"eps":{"type":"number","minimum":0,"default":1e-9,"description":"eps positive, exclusive of 0 (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "train".to_string(),
                description: "Iterated update over samples [[x, target], ...]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights","samples"],"additionalProperties":false,"properties":{"weights":{"type":"array","minItems":1,"maxItems":1000000,"description":"equal non-zero length to x; integers beyond 2^53 rejected (handler-enforced)","items":{"type":"number"}},"samples":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2}},"mu":{"type":"number","minimum":0,"maximum":2,"default":0.5,"description":"mu in (0, 2) exclusive (handler-enforced)"},"eps":{"type":"number","minimum":0,"default":1e-9,"description":"eps positive, exclusive of 0 (handler-enforced)"}}}),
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
