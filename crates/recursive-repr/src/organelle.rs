//! Membrane adapter (codon `mg`) over the real recursive-repr library:
//! ops build a MicroGraph via GraphBuilder and return its canonical
//! content id / edge census. No reimplementation. Registry row 206.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

use crate::graph::GraphBuilder;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn build(input: &Value) -> Result<crate::graph::MicroGraph, OrganelleError> {
    let nrels = input["nrels"]
        .as_u64()
        .ok_or_else(|| err("nrels required"))? as usize;
    if nrels == 0 || nrels > 64 {
        return Err(err("nrels must be 1..=64"));
    }
    let atoms = input["atoms"]
        .as_array()
        .ok_or_else(|| err("atoms array required"))?;
    if atoms.is_empty() || atoms.len() > 4096 {
        return Err(err("atoms must be 1..=4096"));
    }
    let mut b = GraphBuilder::new(nrels);
    for a in atoms {
        let v = a
            .as_u64()
            .ok_or_else(|| err("atoms must be u32 integers"))?;
        if v > u32::MAX as u64 {
            return Err(err("atom out of u32 range"));
        }
        b.atom(v as u32);
    }
    if let Some(edges) = input.get("edges") {
        for e in edges.as_array().ok_or_else(|| err("edges must be array"))? {
            let t = e
                .as_array()
                .ok_or_else(|| err("edge must be [rel,from,to]"))?;
            if t.len() != 3 {
                return Err(err("edge must be [rel,from,to]"));
            }
            let g = |i: usize| {
                t[i].as_u64()
                    .map(|v| v as usize)
                    .ok_or_else(|| err("edge indices must be integers"))
            };
            let (rel, from, to) = (g(0)?, g(1)?, g(2)?);
            if rel >= nrels || from >= atoms.len() || to >= atoms.len() {
                return Err(err("edge index out of range"));
            }
            b.edge(rel, from, to);
        }
    }
    Ok(b.build())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "graph_id" => {
            let g = build(input)?;
            Ok(
                serde_json::json!({"id": hex(&g.id()), "node_count": g.node_count(),
                "nrels": g.nrels(), "edge_count": g.edge_count(0),
                "canonical_bytes": g.canonical_bytes().len()}),
            )
        }
        "edges" => {
            let g = build(input)?;
            let rel = input["rel"].as_u64().unwrap_or(0) as usize;
            if rel >= g.nrels() {
                return Err(err("rel out of range"));
            }
            let edges: Vec<Value> = g
                .edges(rel)
                .iter()
                .map(|(f, t)| serde_json::json!([f, t]))
                .collect();
            Ok(serde_json::json!({"id": hex(&g.id()), "rel": rel,
                "edge_count": g.edge_count(rel), "edges": edges}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "recursive-repr".to_string(), codon: "mg".to_string(),
        version: "0.1.0".to_string(),
        description: "Recursive micrograph representation: canonical content id over atoms/relations (registry row 206)".to_string(),
        contracts: vec![
            Contract { op: "graph_id".to_string(), description: "build micrograph from atoms+edges, return sha256 content id".to_string(), input_schema: serde_json::json!({"type":"object","required":["nrels","atoms"]}), mutation_class: None, required_capability: None },
            Contract { op: "edges".to_string(), description: "build micrograph, list edges of one relation".to_string(), input_schema: serde_json::json!({"type":"object","required":["nrels","atoms"]}), mutation_class: None, required_capability: None },
        ],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec() -> Value {
        serde_json::json!({"nrels": 2, "atoms": [10, 20, 30],
        "edges": [[0, 0, 1], [0, 1, 2], [1, 2, 0]]})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn id_deterministic_and_edge_sensitive() {
        let a = handle_op("graph_id", &spec()).unwrap();
        assert_eq!(a, handle_op("graph_id", &spec()).unwrap());
        assert_eq!(a["id"].as_str().unwrap().len(), 64);
        let mut other = spec();
        other["edges"] = serde_json::json!([[0, 0, 2]]);
        assert_ne!(a["id"], handle_op("graph_id", &other).unwrap()["id"]);
    }
    #[test]
    fn edges_op() {
        let o = handle_op("edges", &spec()).unwrap();
        assert_eq!(o["edge_count"], 2);
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("graph_id", &serde_json::json!({"nrels": 0, "atoms": [1]})).is_err());
        assert!(handle_op(
            "graph_id",
            &serde_json::json!({"nrels": 1, "atoms": [1], "edges": [[0, 0, 9]]})
        )
        .is_err());
        assert!(handle_op("nope", &serde_json::json!({})).is_err());
    }
}
