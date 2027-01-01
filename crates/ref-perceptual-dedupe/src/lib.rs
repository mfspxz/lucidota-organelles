//! ref-perceptual-dedupe (codon `pd`) — exact port of
//! remote-migrations/diogenes/ALGOS/perceptual_dedupe.py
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

/// Wave136: extended invisible set (variation selectors incl.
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
/// Wave136: name the actual JSON shape; non-object inputs and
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
/// Wave136: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_named(input, key, key)
}
#[allow(dead_code)]
fn field_named<'a>(input: &'a Value, key: &str, name: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{name}: missing required field")))
}
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            // Integers beyond 2^53 round through f64; reject rather
            // than silently accept the rounded value.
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
fn point(v: &Value, name: &str) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v, name)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

// Python ints are unbounded: dhash of n values has n-1 bits, so the
// hash is returned as a decimal string (exact for any length).
pub fn compute_dhash(values: &[f64]) -> String {
    // Base-1e9 limbs (little-endian): exact decimal string, O(n^2/30)
    // limb ops instead of O(n^2) single digits with insert(0).
    let mut limbs: Vec<u32> = vec![0];
    for i in 0..values.len().saturating_sub(1) {
        let mut carry = u64::from(values[i] > values[i + 1]);
        for limb in limbs.iter_mut() {
            let v = u64::from(*limb) * 2 + carry;
            *limb = (v % 1_000_000_000) as u32;
            carry = v / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry as u32);
        }
    }
    let mut out = limbs.last().unwrap().to_string();
    for limb in limbs.iter().rev().skip(1) {
        out.push_str(&format!("{limb:09}"));
    }
    out
}
pub fn compute_phash(values: &[f64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    // Divide before summing so huge finite values cannot overflow the
    // mean to inf (which zeroed every bit).
    let n = values.len() as f64;
    let avg: f64 = values.iter().map(|v| v / n).sum();
    let mut bits: u64 = 0;
    if avg == 0.0 && values.iter().any(|v| *v != 0.0) {
        // Divide-first underflowed/cancelled the mean to 0 (subnormal
        // or cancelling huge values): compare in max-scaled space so
        // the sign of the true mean decides the bits.
        let scale = values.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let mean_ratio: f64 = values.iter().map(|v| (v / scale) / n).sum();
        for v in &values[..values.len().min(64)] {
            bits = (bits << 1) | u64::from(v / scale >= mean_ratio);
        }
        return bits;
    }
    for v in &values[..values.len().min(64)] {
        bits = (bits << 1) | u64::from(*v >= avg);
    }
    bits
}

/// Wave101: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required, got {}", shape(v))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "dhash" => {
            check_fields(input, &["values"], "input")?;
            // Wave101: cap before conversion; a mistyped element past
            // the cap masked the cap error.
            if input["values"].as_array().map(|a| a.len()).unwrap_or(0) > 100_000 {
                return Err(err("values exceeds 100000"));
            }
            let _ = field(input, "values")?;
            let values = f64_list(&input["values"], "values")?;
            if values.len() < 2 {
                return Err(err("dhash requires at least 2 values"));
            }
            Ok(serde_json::json!({"hash": compute_dhash(&values),
                "bits": values.len() - 1}))
        }
        "phash" => {
            check_fields(input, &["values"], "input")?;
            // Wave101: cap before conversion (as dhash).
            if input["values"].as_array().map(|a| a.len()).unwrap_or(0) > 64 {
                return Err(err("phash requires 1..=64 values"));
            }
            let _ = field(input, "values")?;
            let values = f64_list(&input["values"], "values")?;
            if values.is_empty() {
                return Err(err("phash requires 1..=64 values"));
            }
            Ok(serde_json::json!({"hash": compute_phash(&values)}))
        }
        "hamming" => {
            check_fields(input, &["a", "b"], "input")?;
            let a = field(input, "a")?
                .as_u64()
                .ok_or_else(|| err(format!("a: expected u64, got {}", shape(&input["a"]))))?;
            let b = field(input, "b")?
                .as_u64()
                .ok_or_else(|| err(format!("b: expected u64, got {}", shape(&input["b"]))))?;
            Ok(serde_json::json!({"hamming": (a ^ b).count_ones()}))
        }
        "cluster" => {
            check_fields(input, &["hashes", "max_distance"], "input")?;
            // max_distance before hashes: a mistyped optional must not
            // be masked by hashes shape/cap/name errors (wave68).
            let max_distance = match input.get("max_distance") {
                None => 4,
                Some(v) => v.as_u64().filter(|m| *m <= 64).ok_or_else(|| {
                    err(format!(
                        "max_distance must be an integer in 0..=64, got {}",
                        shape(v)
                    ))
                })? as u32,
            };
            // Sorted-name iteration (serde_json object); Python used dict
            // insertion order — identical when names arrive sorted.
            let hashes = field(input, "hashes")?.as_object().ok_or_else(|| {
                err(format!(
                    "hashes: expected object, got {}",
                    shape(&input["hashes"])
                ))
            })?;
            if hashes.len() > 100_000 {
                return Err(err("hashes exceeds 100000"));
            }
            // Wave101: invisible/bidi/unbounded names clustered
            // beside the plain name.
            if hashes.keys().any(|k| !canonical_id(k)) {
                return Err(err("hash names must be canonical identities"));
            }
            let get = |k: &str| {
                hashes[k].as_u64().ok_or_else(|| {
                    err(format!(
                        "hashes.{}: expected u64, got {}",
                        echo(k),
                        shape(&hashes[k])
                    ))
                })
            };
            let mut clusters: Vec<Vec<String>> = Vec::new();
            let mut heads: Vec<u64> = Vec::new();
            // Greedy head scan is quadratic in distinct clusters;
            // budget pair checks like wave67 possum (wave68).
            let mut pair_checks: u64 = 0;
            for k in hashes.keys() {
                let h = get(k)?;
                let mut placed = false;
                for (c, head) in clusters.iter_mut().zip(heads.iter()) {
                    pair_checks += 1;
                    if pair_checks > 10_000_000 {
                        return Err(err("cluster pair-check budget exceeded"));
                    }
                    if (h ^ head).count_ones() <= max_distance {
                        c.push(k.clone());
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    clusters.push(vec![k.clone()]);
                    heads.push(h);
                }
            }
            Ok(serde_json::json!({"clusters": clusters,
                "n_clusters": clusters.len(), "n_hashes": hashes.len()}))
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
        name: "perceptual-dedupe".to_string(),
        codon: "pd".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference perceptual hash dedupe organelle (ALGOS perceptual_dedupe.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "dhash".to_string(),
                description: "Difference hash bits of a value series".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":100000,"description":"finite numbers, integers within 2^53 exact range (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "phash".to_string(),
                description: "Average hash bits (first 64 values)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":64,"description":"finite numbers, integers within 2^53 exact range (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hamming".to_string(),
                description: "Bit-count hamming distance of two hashes".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"integer","minimum":0,"description":"u64 0..=18446744073709551615 (handler-enforced)"},"b":{"type":"integer","minimum":0,"description":"u64 0..=18446744073709551615 (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "cluster".to_string(),
                description: "Greedy cluster names by phash distance to cluster head".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["hashes"],"properties":{"hashes":{"type":"object","additionalProperties":{"type":"integer","minimum":0},"description":"canonical hash names (non-blank unpadded, at most 4096 chars, no control/invisible) to u64 values, at most 100000 entries, pair-check budget 10000000 (handler-enforced)"},"max_distance":{"type":"integer","minimum":0,"maximum":64,"default":4}}}),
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
