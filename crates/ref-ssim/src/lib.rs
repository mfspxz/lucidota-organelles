//! ref-ssim (codon `si`) — exact port of
//! remote-migrations/diogenes/ALGOS/ssim.py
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

/// Wave133: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes;
/// truncation is now marked with U+2026.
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
/// Wave133: name the actual JSON shape; non-object inputs and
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
/// Wave133: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "values")
}
fn f64_list_named(v: &Value, field: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{field}: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            // Integers beyond 2^53 round through f64; distinct samples
            // looked identical. Reject (wave64, as auc/gini).
            if let Some(u) = x.as_u64() {
                if u > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            if let Some(i) = x.as_i64() {
                if i.unsigned_abs() > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{field}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value (wave64, as auc/gini).
    let v = field(input, key)?;
    if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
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
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

pub fn ssim(
    x: &[f64],
    y: &[f64],
    dynamic_range: f64,
    k1: f64,
    k2: f64,
) -> Result<f64, OrganelleError> {
    if x.len() != y.len() {
        return Err(err("samples must have equal length"));
    }
    if x.is_empty() {
        return Err(err("samples must not be empty"));
    }
    if x.len() > 1_000_000 {
        return Err(err("samples capped at 1000000"));
    }
    if !x.iter().chain(y).all(|v| v.is_finite())
        || ![dynamic_range, k1, k2].iter().all(|v| v.is_finite())
    {
        return Err(err("finite numbers required"));
    }
    if dynamic_range <= 0.0 || k1 <= 0.0 || k2 <= 0.0 {
        return Err(err("dynamic_range, k1 and k2 must be positive"));
    }
    // SSIM is invariant under jointly scaling samples and dynamic_range;
    // scale so squares neither overflow (1e308) nor underflow.
    let s = x
        .iter()
        .chain(y)
        .map(|v| v.abs())
        .fold(dynamic_range, f64::max);
    let xs: Vec<f64> = x.iter().map(|v| v / s).collect();
    let ys: Vec<f64> = y.iter().map(|v| v / s).collect();
    let n = xs.len() as f64;
    let mx: f64 = xs.iter().sum::<f64>() / n;
    let my: f64 = ys.iter().sum::<f64>() / n;
    let vx: f64 = xs.iter().map(|v| (v - mx).powi(2)).sum::<f64>() / n;
    let vy: f64 = ys.iter().map(|v| (v - my).powi(2)).sum::<f64>() / n;
    let cov: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(a, b)| (a - mx) * (b - my))
        .sum::<f64>()
        / n;
    // dynamic_range / s <= 1, so scale before multiplying by k: k*range
    // overflowed even when the scaled constant was small.
    let c1 = (k1 * (dynamic_range / s)).powi(2);
    let c2 = (k2 * (dynamic_range / s)).powi(2);
    // Factorwise: c1/c2 can underflow to 0 when samples >> dynamic_range;
    // a 0/0 factor means that component is identical, i.e. factor 1.
    // A constant that overflowed to inf dominates its factor: limit 1,
    // not inf/inf = NaN.
    let factor = |num: f64, den: f64, c: f64| {
        if c.is_infinite() || den + c == 0.0 {
            1.0
        } else {
            (num + c) / (den + c)
        }
    };
    let lum = factor(2.0 * mx * my, mx * mx + my * my, c1);
    let con = factor(2.0 * cov, vx + vy, c2);
    let out = (lum * con).clamp(-1.0, 1.0) + 0.0;
    if out.is_finite() {
        Ok(out)
    } else {
        Err(err("ssim not finite"))
    }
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
        "ssim" => {
            check_keys(input, &["x", "y", "dynamic_range", "k1", "k2"])?;
            // Params and shape/cap validated before converting samples
            // (wave64): no unbounded conversion work, and mistyped
            // params are not masked by mistyped sample elements.
            let (dynamic_range, k1, k2) = (
                num_or(input, "dynamic_range", 255.0)?,
                num_or(input, "k1", 0.01)?,
                num_or(input, "k2", 0.03)?,
            );
            let (xa, ya) = (req_array(input, "x")?, req_array(input, "y")?);
            if xa.len() != ya.len() {
                return Err(err("samples must have equal length"));
            }
            if xa.len() > 1_000_000 {
                return Err(err("samples capped at 1000000"));
            }
            let (x, y) = (
                f64_list_named(&input["x"], "x")?,
                f64_list_named(&input["y"], "y")?,
            );
            Ok(
                serde_json::json!({"ssim": ssim(&x, &y, dynamic_range, k1, k2)?,
                "n": x.len()}),
            )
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
        name: "ssim".to_string(),
        codon: "si".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference SSIM organelle (ALGOS ssim.py port)".to_string(),
        contracts: vec![Contract {
            op: "ssim".to_string(),
            description: "Structural similarity of equal-length samples".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","y"],"properties":{"x":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number","description":"finite; integers beyond 2^53 rejected (handler-enforced)"}},"y":{"type":"array","minItems":1,"maxItems":1000000,"description":"must have the same length as x (handler-enforced)","items":{"type":"number","description":"finite; integers beyond 2^53 rejected (handler-enforced)"}},"dynamic_range":{"type":"number","minimum":0,"description":"must be > 0 (exclusive bound, handler-enforced); default 255"},"k1":{"type":"number","minimum":0,"description":"must be > 0 (exclusive bound, handler-enforced); default 0.01"},"k2":{"type":"number","minimum":0,"description":"must be > 0 (exclusive bound, handler-enforced); default 0.03"}}}),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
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
