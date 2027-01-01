//! ref-honeybee (codon `hb`) — exact port of
//! remote-migrations/diogenes/ALGOS/honeybee_store.py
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

/// Wave135: extended invisible set (variation selectors incl.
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
/// Wave135: name the actual JSON shape; non-object inputs and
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
/// Wave135: missing vs null vs mistyped are distinct error classes.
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
fn req_object<'a>(
    input: &'a Value,
    key: &str,
) -> Result<&'a serde_json::Map<String, Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_object()
        .ok_or_else(|| err(format!("{key}: expected object, got {}", shape(v))))
}
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "{name}[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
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

fn nonneg(v: f64, key: &str) -> Result<f64, OrganelleError> {
    if v < 0.0 {
        Err(err(format!("{key} must be non-negative")))
    } else {
        Ok(v)
    }
}
fn flows(input: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = req_array(input, key)?;
    if arr.len() > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 entries")));
    }
    let xs = f64_list(&input[key], key)?;
    if xs.iter().any(|x| *x < 0.0) {
        return Err(err(format!("{key} entries must be non-negative")));
    }
    Ok(xs)
}
fn dance_params(input: &Value) -> Result<(f64, f64, f64), OrganelleError> {
    // Parsed before required fields (wave66): mistyped base/gain/limit
    // must not be masked by store/flow/delta errors. Defaults preserved.
    let base = nonneg(num_or(input, "base", 1.0)?, "base")?;
    let gain = nonneg(num_or(input, "gain", 1.0)?, "gain")?;
    // limit < 0 panics f64::clamp(0.0, limit); reject it instead.
    let limit = nonneg(num_or(input, "limit", 10.0)?, "limit")?;
    Ok((base, gain, limit))
}
fn dance(delta: f64, base: f64, gain: f64, limit: f64) -> f64 {
    // gain*delta overflow is +inf, which clamps to limit: saturation,
    // not a null. delta/base/gain are finite, so no NaN can arise.
    // +0.0 normalises a -0.0 result (base/gain*delta both -0).
    (base + gain * delta).clamp(0.0, limit) + 0.0
}

fn mul3(a: f64, b: f64, c: f64) -> f64 {
    // a*b*c via mantissa/exponent split: intermediate products may
    // overflow/underflow while the true product is in range.
    if a == 0.0 || b == 0.0 || c == 0.0 {
        return 0.0;
    }
    let split = |x: f64| {
        let bits = x.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i32;
        if exp == 0 {
            // Subnormal: scale up exactly, adjust exponent.
            let y = x * 2f64.powi(64);
            let yb = y.to_bits();
            (
                f64::from_bits((yb & !(0x7ffu64 << 52)) | (1023u64 << 52)),
                ((yb >> 52) & 0x7ff) as i32 - 1023 - 64,
            )
        } else {
            (
                f64::from_bits((bits & !(0x7ffu64 << 52)) | (1023u64 << 52)),
                exp - 1023,
            )
        }
    };
    let (ma, ea) = split(a);
    let (mb, eb) = split(b);
    let (mc, ec) = split(c);
    let mant = ma * mb * mc; // in [1, 8), sign carried by mantissas
    let exp = ea + eb + ec;
    if exp > 1023 {
        return if mant < 0.0 {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let half = exp / 2;
    (mant * 2f64.powi(half)) * 2f64.powi(exp - half)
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
                    "store", "inflow", "outflow", "alpha", "beta", "dt", "base", "gain", "limit",
                ],
            )?;
            let (base, gain, limit) = dance_params(input)?;
            let alpha = nonneg(num_or(input, "alpha", 1.0)?, "alpha")?;
            let beta = nonneg(num_or(input, "beta", 1.0)?, "beta")?;
            let dt = nonneg(num_or(input, "dt", 1.0)?, "dt")?;
            let store0 = nonneg(num(input, "store")?, "store")?;
            // Wave101: both flow caps before converting either; a
            // mistyped inflow element masked the outflow cap error.
            for key in ["inflow", "outflow"] {
                if input[key].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
                    return Err(err(format!("{key} exceeds 1000000 entries")));
                }
            }
            let inflow = flows(input, "inflow")?;
            let outflow = flows(input, "outflow")?;
            let direct = alpha * inflow.iter().sum::<f64>() - beta * outflow.iter().sum::<f64>();
            // inf - inf cancellation: rescale flows and rates, then
            // multiply back with an exponent-split product.
            let delta = if direct.is_finite() {
                direct + 0.0
            } else {
                let m = inflow
                    .iter()
                    .chain(outflow.iter())
                    .fold(0.0f64, |acc, x| acc.max(*x));
                let a = alpha.max(beta);
                if m == 0.0 || a == 0.0 {
                    0.0
                } else {
                    let sin: f64 = inflow.iter().map(|x| x / m).sum();
                    let sout: f64 = outflow.iter().map(|x| x / m).sum();
                    mul3(m, a, (alpha / a) * sin - (beta / a) * sout) + 0.0
                }
            };
            let store = (store0 + dt * delta).max(0.0);
            if !delta.is_finite() || !store.is_finite() {
                return Err(err("store/delta out of finite range"));
            }
            Ok(serde_json::json!({"store": store, "delta": delta,
                "dance_duration": dance(delta, base, gain, limit)}))
        }
        "dance" => {
            check_keys(input, &["delta_store", "base", "gain", "limit"])?;
            let (base, gain, limit) = dance_params(input)?;
            Ok(serde_json::json!({"dance_duration":
            dance(num(input, "delta_store")?, base, gain, limit)}))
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
        name: "honeybee".to_string(),
        codon: "hb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference honeybee store organelle (ALGOS honeybee_store.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "update".to_string(),
                description: "Common-store update + dance duration (labelled composition)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["store","inflow","outflow"],"properties":{"store":{"type":"number","minimum":0,"description":"finite >= 0 (handler-enforced)"},"inflow":{"type":"array","items":{"type":"number","minimum":0},"maxItems":1000000,"description":"finite non-negative, integers within 2^53 exact range (handler-enforced)"},"outflow":{"type":"array","items":{"type":"number","minimum":0},"maxItems":1000000,"description":"finite non-negative, integers within 2^53 exact range (handler-enforced)"},"alpha":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"beta":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"dt":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"base":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"gain":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"limit":{"type":"number","minimum":0,"description":"finite >= 0, default 10 (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "dance".to_string(),
                description: "Dance duration from store delta".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["delta_store"],"properties":{"delta_store":{"type":"number","description":"finite (handler-enforced)"},"base":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"gain":{"type":"number","minimum":0,"description":"finite >= 0, default 1 (handler-enforced)"},"limit":{"type":"number","minimum":0,"description":"finite >= 0, default 10 (handler-enforced)"}}}),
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
