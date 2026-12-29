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

pub fn expand(values: &[f64], m: usize, salt: &str) -> Result<Vec<f64>, OrganelleError> {
    if m == 0 {
        return Err(err("m must be positive"));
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
    Ok(out)
}
pub fn top_k_mask(values: &[f64], k: i64) -> Vec<i64> {
    let k = k.max(0).min(values.len() as i64) as usize;
    let mut idx: Vec<usize> = (0..values.len()).collect();
    idx.sort_by(|&a, &b| values[b].partial_cmp(&values[a]).unwrap().then(a.cmp(&b)));
    let winners: std::collections::HashSet<usize> = idx[..k].iter().copied().collect();
    (0..values.len())
        .map(|i| if winners.contains(&i) { 1 } else { 0 })
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "expand" => {
            let m = input["m"].as_u64().ok_or_else(|| err("m required"))? as usize;
            if m > 10_000_000 {
                return Err(err("m out of range"));
            }
            let salt = match input.get("salt") {
                None => "",
                Some(v) => v.as_str().ok_or_else(|| err("salt must be a string"))?,
            };
            Ok(serde_json::json!({"vector":
                expand(&f64_list(&input["values"])?, m, salt)?, "m": m}))
        }
        "top_k_mask" => {
            let k = input["k"].as_i64().ok_or_else(|| err("k required"))?;
            if k < 0 {
                return Err(err("k must be non-negative"));
            }
            Ok(serde_json::json!({"mask":
                top_k_mask(&f64_list(&input["values"])?, k)}))
        }
        "hamming" => {
            let a = input["a"]
                .as_array()
                .ok_or_else(|| err("a array required"))?;
            let b = input["b"]
                .as_array()
                .ok_or_else(|| err("b array required"))?;
            if a.len() != b.len() {
                return Err(err("vectors must be same length"));
            }
            // Numeric comparison: 1 and 1.0 are the same value;
            // non-numeric elements are rejected, not compared as
            // opaque JSON.
            let a = f64_list(&input["a"])?;
            let b = f64_list(&input["b"])?;
            let d = a.iter().zip(&b).filter(|(x, y)| x != y).count();
            Ok(serde_json::json!({"hamming": d}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["values", "m"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "top_k_mask".to_string(),
                description: "1/0 mask of the k largest values (ties by index)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["values", "k"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hamming".to_string(),
                description: "Hamming distance of two equal-length vectors".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["a", "b"]}),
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
