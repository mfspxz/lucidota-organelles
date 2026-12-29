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
    let mut digits: Vec<u8> = vec![0];
    for i in 0..values.len().saturating_sub(1) {
        let mut carry = u8::from(values[i] > values[i + 1]);
        for d in digits.iter_mut().rev() {
            let v = *d * 2 + carry;
            *d = v % 10;
            carry = v / 10;
        }
        if carry > 0 {
            digits.insert(0, carry);
        }
    }
    digits.iter().map(|d| (b'0' + d) as char).collect()
}
pub fn compute_phash(values: &[f64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let avg: f64 = values.iter().sum::<f64>() / values.len() as f64;
    let mut bits: u64 = 0;
    for v in &values[..values.len().min(64)] {
        bits = (bits << 1) | u64::from(*v >= avg);
    }
    bits
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "dhash" => {
            let values = f64_list(&input["values"])?;
            Ok(serde_json::json!({"hash": compute_dhash(&values),
                "bits": values.len().saturating_sub(1)}))
        }
        "phash" => Ok(serde_json::json!({"hash":
            compute_phash(&f64_list(&input["values"])?)})),
        "hamming" => {
            let a = input["a"].as_u64().ok_or_else(|| err("a required (u64)"))?;
            let b = input["b"].as_u64().ok_or_else(|| err("b required (u64)"))?;
            Ok(serde_json::json!({"hamming": (a ^ b).count_ones()}))
        }
        "cluster" => {
            // Sorted-name iteration (serde_json object); Python used dict
            // insertion order — identical when names arrive sorted.
            let hashes = input["hashes"]
                .as_object()
                .ok_or_else(|| err("hashes object required"))?;
            let max_distance = input["max_distance"].as_u64().unwrap_or(4) as u32;
            let get = |k: &str| {
                hashes[k]
                    .as_u64()
                    .ok_or_else(|| err("hash values must be u64"))
            };
            let mut clusters: Vec<Vec<String>> = Vec::new();
            for k in hashes.keys() {
                let h = get(k)?;
                let mut placed = false;
                for c in clusters.iter_mut() {
                    if (h ^ get(&c[0])?).count_ones() <= max_distance {
                        c.push(k.clone());
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    clusters.push(vec![k.clone()]);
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
