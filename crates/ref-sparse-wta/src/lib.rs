//! ref-sparse-wta (codon `sw`) — exact port of
//! remote-migrations/diogenes/ALGOS/sparse_wta.py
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
            // Integers beyond 2^53 round through f64; reject rather
            // than silently accept the rounded value (wave68).
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err("integer beyond exact f64 range"));
            }
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

pub fn expand(values: &[f64], m: usize, salt: &str) -> Result<Vec<f64>, OrganelleError> {
    if m == 0 || m > 10_000_000 {
        return Err(err("m out of range"));
    }
    if values.len() > 1_000_000 {
        return Err(err("values out of range"));
    }
    // Wave101: salt is re-formatted/re-hashed per value per round;
    // values and salt were capped separately, their product was not.
    if values.len().saturating_mul(salt.len()) > 10_000_000 {
        return Err(err("salt work budget exceeded (10000000 value-bytes)"));
    }
    let mut out = vec![0.0f64; m];
    for (i, v) in values.iter().enumerate() {
        for r in 0..3 {
            use sha2::Digest;
            let h = sha2::Sha256::digest(format!("{salt}:{i}:{r}").as_bytes());
            let j = (u64::from_be_bytes(h[..8].try_into().unwrap()) % m as u64) as usize;
            let sign = if h[8] & 1 == 1 { 1.0 } else { -1.0 };
            out[j] += sign * v;
        }
    }
    if out.iter().any(|v| !v.is_finite()) {
        return Err(err("expanded vector is not finite"));
    }
    for v in &mut out {
        if *v == 0.0 {
            *v = 0.0;
        }
    }
    Ok(out)
}
pub fn top_k_mask(values: &[f64], k: i64) -> Vec<i64> {
    let k = k.max(0).min(values.len() as i64) as usize;
    let mut idx: Vec<usize> = (0..values.len()).collect();
    // NaN (direct-API only; handle_op rejects it) sorts last, never panics.
    let key = |v: f64| if v.is_nan() { f64::NEG_INFINITY } else { v };
    idx.sort_by(|&a, &b| {
        key(values[b])
            .partial_cmp(&key(values[a]))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    let winners: std::collections::HashSet<usize> = idx[..k].iter().copied().collect();
    (0..values.len())
        .map(|i| if winners.contains(&i) { 1 } else { 0 })
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "expand" => {
            check_keys(input, &["values", "m", "salt"])?;
            let m = input["m"].as_u64().ok_or_else(|| err("m required"))? as usize;
            if m == 0 || m > 10_000_000 {
                return Err(err("m out of range"));
            }
            let salt = match input.get("salt") {
                None => "",
                Some(v) => v.as_str().ok_or_else(|| err("salt must be a string"))?,
            };
            // Salt is re-hashed per value per round (wave68).
            if salt.len() > 4096 {
                return Err(err("salt exceeds 4096 cap"));
            }
            if input["values"].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
                return Err(err("values out of range"));
            }
            Ok(serde_json::json!({"vector":
                expand(&f64_list(&input["values"])?, m, salt)?, "m": m}))
        }
        "top_k_mask" => {
            check_keys(input, &["values", "k"])?;
            if input["values"].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
                return Err(err("values out of range"));
            }
            let k = input["k"].as_i64().ok_or_else(|| err("k required"))?;
            if k < 0 {
                return Err(err("k must be non-negative"));
            }
            Ok(serde_json::json!({"mask":
                top_k_mask(&f64_list(&input["values"])?, k)}))
        }
        "hamming" => {
            check_keys(input, &["a", "b"])?;
            let a = input["a"]
                .as_array()
                .ok_or_else(|| err("a array required"))?;
            let b = input["b"]
                .as_array()
                .ok_or_else(|| err("b array required"))?;
            // Wave101: cap before length mismatch; mismatch masked it.
            if a.len() > 1_000_000 || b.len() > 1_000_000 {
                return Err(err("vectors out of range"));
            }
            if a.len() != b.len() {
                return Err(err("vectors must be same length"));
            }
            // Numeric comparison: 1 and 1.0 are the same value;
            // non-numeric elements are rejected, not compared as
            // opaque JSON.
            // Not f64_list: hamming compares exactly, so integers
            // beyond 2^53 are valid here (pinned wave35); only
            // non-numbers / non-finite floats are rejected (wave68).
            for v in a.iter().chain(b.iter()) {
                let ok = v.as_i64().is_some()
                    || v.as_u64().is_some()
                    || v.as_f64().is_some_and(|f| f.is_finite());
                if !ok {
                    return Err(err("finite numbers required"));
                }
            }
            // Exact numeric equality: large integers must not collapse
            // through f64 (9007199254740993 vs ...992), while 1 == 1.0
            // and 1e19 == 10000000000000000000 stay equal.
            fn as_int(v: &Value) -> Option<i128> {
                v.as_i64()
                    .map(|x| x as i128)
                    .or_else(|| v.as_u64().map(|x| x as i128))
            }
            fn num_eq(x: &Value, y: &Value) -> bool {
                match (as_int(x), as_int(y)) {
                    (Some(a), Some(b)) => a == b,
                    (Some(a), None) | (None, Some(a)) => {
                        let f = if as_int(x).is_some() {
                            y.as_f64().unwrap()
                        } else {
                            x.as_f64().unwrap()
                        };
                        f.fract() == 0.0 && f.abs() < 1.7014118346046923e38 && f as i128 == a
                    }
                    (None, None) => x.as_f64() == y.as_f64(),
                }
            }
            let d = a
                .iter()
                .zip(b.iter())
                .filter(|(x, y)| !num_eq(x, y))
                .count();
            Ok(serde_json::json!({"hamming": d}))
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
        name: "sparse-wta".to_string(),
        codon: "sw".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference sparse winner-take-all organelle (ALGOS sparse_wta.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "expand".to_string(),
                description: "Hash-expand values into m dims (sha256 salt:i:r, 3 rounds)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values","m"],"properties":{"values":{"type":"array","items":{"type":"number"},"maxItems":1000000},"m":{"type":"integer","minimum":1,"maximum":10000000},"salt":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "top_k_mask".to_string(),
                description: "1/0 mask of the k largest values (ties by index)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values","k"],"properties":{"values":{"type":"array","items":{"type":"number"},"maxItems":1000000},"k":{"type":"integer","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hamming".to_string(),
                description: "Hamming distance of two equal-length vectors".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","items":{"type":"number"},"maxItems":1000000},"b":{"type":"array","items":{"type":"number"},"maxItems":1000000}}}),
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
