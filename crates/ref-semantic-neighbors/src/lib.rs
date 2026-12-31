//! ref-semantic-neighbors (codon `sn`) — exact port of
//! remote-migrations/diogenes/ALGOS/semantic_neighbors.py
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

/// Wave98: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            // Integers beyond 2^53 round through f64; distinct values
            // looked identical. Reject (wave65, as ssim/auc/gini).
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

fn cosine_checked(a: &[f64], b: &[f64]) -> Result<f64, OrganelleError> {
    if a.len() > 1_000_000 {
        return Err(err("vector out of range"));
    }
    if a.len() != b.len() || a.is_empty() {
        return Err(err("vectors must be non-empty and equal length"));
    }
    if !a.iter().chain(b).all(|x| x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    // Scale by max |component| so squares neither overflow (1e308) nor underflow.
    let scale = |v: &[f64]| v.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
    let (sa, sb) = (scale(a), scale(b));
    if sa == 0.0 || sb == 0.0 {
        return Err(err("cosine undefined for zero vector"));
    }
    let dot: f64 = a.iter().zip(b).map(|(x, y)| (x / sa) * (y / sb)).sum();
    let na: f64 = a.iter().map(|x| (x / sa).powi(2)).sum::<f64>().sqrt();
    let nb: f64 = b.iter().map(|y| (y / sb).powi(2)).sum::<f64>().sqrt();
    let out = dot / (na * nb);
    if out.is_finite() {
        let out = out.clamp(-1.0, 1.0);
        Ok(if out == 0.0 { 0.0 } else { out })
    } else {
        Err(err("cosine not finite"))
    }
}
pub fn cosine(a: &[f64], b: &[f64]) -> f64 {
    cosine_checked(a, b).unwrap_or(0.0)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "cosine" => {
            check_keys(input, &["a", "b"])?;
            Ok(serde_json::json!({"cosine":
            cosine_checked(&f64_list(&input["a"])?, &f64_list(&input["b"])?)?}))
        }
        "neighbors" => {
            check_keys(input, &["documents", "doc_id", "k"])?;
            // Optional k parsed first: mistyped k must not be masked by
            // document shape/id errors (wave65).
            let k = match input.get("k") {
                None => 5usize,
                Some(v) => v
                    .as_u64()
                    .filter(|k| *k >= 1)
                    .ok_or_else(|| err("k must be a positive integer"))?
                    as usize,
            };
            let docs = input["documents"]
                .as_object()
                .ok_or_else(|| err("documents object required"))?;
            let doc_id = input["doc_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| err("doc_id required (non-blank)"))?;
            if docs.len() > 100_000 {
                return Err(err("documents out of range"));
            }
            if docs.keys().any(|d| d.trim().is_empty()) {
                return Err(err("document ids must be non-blank"));
            }
            let v = f64_list(
                docs.get(doc_id)
                    .ok_or_else(|| err("doc_id not in documents"))?,
            )?;
            cosine_checked(&v, &v)?;
            let mut scored: Vec<(String, f64)> = Vec::new();
            for (d, w) in docs {
                if d != doc_id {
                    scored.push((d.clone(), cosine_checked(&v, &f64_list(w)?)?));
                }
            }
            scored.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.0.cmp(&b.0))
            });
            scored.truncate(k);
            Ok(serde_json::json!({"neighbors": scored.iter()
                .map(|(d, s)| serde_json::json!({"id": d, "score": s}))
                .collect::<Vec<_>>(), "doc_id": doc_id, "n_documents": docs.len()}))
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
        name: "semantic-neighbors".to_string(),
        codon: "sn".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference semantic neighbors organelle (ALGOS semantic_neighbors.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "neighbors".to_string(),
                description: "Top-k cosine neighbors of doc_id among documents".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["documents","doc_id"],"properties":{"documents":{"type":"object","additionalProperties":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}}},"doc_id":{"type":"string","minLength":1},"k":{"type":"integer","minimum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "cosine".to_string(),
                description: "Cosine similarity (equal-length non-zero vectors, scaled)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}},"b":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}}}}),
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
