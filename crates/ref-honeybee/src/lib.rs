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

/// Wave101: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            // Integers beyond 2^53 round through f64; distinct values
            // looked identical. Reject (wave66, as fisher/ssim).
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
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value (wave66, as fisher).
    if let Some(u) = input[key].as_u64() {
        if u > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    if let Some(i) = input[key].as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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

fn nonneg(v: f64, key: &str) -> Result<f64, OrganelleError> {
    if v < 0.0 {
        Err(err(format!("{key} must be non-negative")))
    } else {
        Ok(v)
    }
}
fn flows(input: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    if input[key].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 entries")));
    }
    let xs = f64_list(&input[key])?;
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
        .ok_or_else(|| err("object input required"))?;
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["store","inflow","outflow"],"properties":{"store":{"type":"number","minimum":0},"inflow":{"type":"array","items":{"type":"number","minimum":0},"maxItems":1000000},"outflow":{"type":"array","items":{"type":"number","minimum":0},"maxItems":1000000},"alpha":{"type":"number","minimum":0},"beta":{"type":"number","minimum":0},"dt":{"type":"number","minimum":0},"base":{"type":"number","minimum":0},"gain":{"type":"number","minimum":0},"limit":{"type":"number","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "dance".to_string(),
                description: "Dance duration from store delta".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["delta_store"],"properties":{"delta_store":{"type":"number"},"base":{"type":"number","minimum":0},"gain":{"type":"number","minimum":0},"limit":{"type":"number","minimum":0}}}),
                mutation_class: None,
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
