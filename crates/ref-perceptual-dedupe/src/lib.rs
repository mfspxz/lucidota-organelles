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
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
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

fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {k} in {what}")));
    }
    Ok(())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "dhash" => {
            check_fields(input, &["values"], "input")?;
            let values = f64_list(&input["values"])?;
            if values.len() > 100_000 {
                return Err(err("values exceeds 100000"));
            }
            if values.len() < 2 {
                return Err(err("dhash requires at least 2 values"));
            }
            Ok(serde_json::json!({"hash": compute_dhash(&values),
                "bits": values.len() - 1}))
        }
        "phash" => {
            check_fields(input, &["values"], "input")?;
            let values = f64_list(&input["values"])?;
            if values.is_empty() || values.len() > 64 {
                return Err(err("phash requires 1..=64 values"));
            }
            Ok(serde_json::json!({"hash": compute_phash(&values)}))
        }
        "hamming" => {
            check_fields(input, &["a", "b"], "input")?;
            let a = input["a"].as_u64().ok_or_else(|| err("a required (u64)"))?;
            let b = input["b"].as_u64().ok_or_else(|| err("b required (u64)"))?;
            Ok(serde_json::json!({"hamming": (a ^ b).count_ones()}))
        }
        "cluster" => {
            check_fields(input, &["hashes", "max_distance"], "input")?;
            // Sorted-name iteration (serde_json object); Python used dict
            // insertion order — identical when names arrive sorted.
            let hashes = input["hashes"]
                .as_object()
                .ok_or_else(|| err("hashes object required"))?;
            if hashes.len() > 100_000 {
                return Err(err("hashes exceeds 100000"));
            }
            if hashes.keys().any(|k| k.trim().is_empty()) {
                return Err(err("hash names must be non-empty"));
            }
            let max_distance = match input.get("max_distance") {
                None => 4,
                Some(v) => v
                    .as_u64()
                    .filter(|m| *m <= 64)
                    .ok_or_else(|| err("max_distance must be an integer in 0..=64"))?
                    as u32,
            };
            let get = |k: &str| {
                hashes[k]
                    .as_u64()
                    .ok_or_else(|| err("hash values must be u64"))
            };
            let mut clusters: Vec<Vec<String>> = Vec::new();
            let mut heads: Vec<u64> = Vec::new();
            for k in hashes.keys() {
                let h = get(k)?;
                let mut placed = false;
                for (c, head) in clusters.iter_mut().zip(heads.iter()) {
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
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["values"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "phash".to_string(),
                description: "Average hash bits (first 64 values)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["values"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hamming".to_string(),
                description: "Bit-count hamming distance of two hashes".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["a", "b"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "cluster".to_string(),
                description: "Greedy cluster names by phash distance to cluster head".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["hashes"]}),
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
