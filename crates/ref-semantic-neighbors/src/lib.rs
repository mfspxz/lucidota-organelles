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

pub fn cosine(a: &[f64], b: &[f64]) -> f64 {
    let den =
        a.iter().map(|x| x * x).sum::<f64>().sqrt() * b.iter().map(|y| y * y).sum::<f64>().sqrt();
    if den == 0.0 {
        0.0
    } else {
        a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>() / den
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "cosine" => Ok(serde_json::json!({"cosine":
            cosine(&f64_list(&input["a"])?, &f64_list(&input["b"])?)})),
        "neighbors" => {
            let docs = input["documents"]
                .as_object()
                .ok_or_else(|| err("documents object required"))?;
            let doc_id = input["doc_id"]
                .as_str()
                .ok_or_else(|| err("doc_id required"))?;
            let k = input["k"].as_u64().unwrap_or(5) as usize;
            let v = f64_list(
                docs.get(doc_id)
                    .ok_or_else(|| err("doc_id not in documents"))?,
            )?;
            let mut scored: Vec<(String, f64)> = Vec::new();
            for (d, w) in docs {
                if d != doc_id {
                    scored.push((d.clone(), cosine(&v, &f64_list(w)?)));
                }
            }
            scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
            scored.truncate(k);
            Ok(serde_json::json!({"neighbors": scored.iter()
                .map(|(d, s)| serde_json::json!({"id": d, "score": s}))
                .collect::<Vec<_>>(), "doc_id": doc_id, "n_documents": docs.len()}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["documents", "doc_id"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "cosine".to_string(),
                description: "Cosine similarity (zip-truncated dot, full norms)".to_string(),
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
