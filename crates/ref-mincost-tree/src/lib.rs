//! ref-mincost-tree (codon `mt`) — exact port of
//! remote-migrations/diogenes/ALGOS/minimum_cost_tree.py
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

pub fn length(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "length" => Ok(serde_json::json!({"length":
            length(point(&input["a"])?, point(&input["b"])?)})),
        "tree_cost" => {
            let nodes_obj = input["nodes"]
                .as_object()
                .ok_or_else(|| err("nodes object required"))?;
            let mut nodes: std::collections::HashMap<String, (f64, f64)> =
                std::collections::HashMap::new();
            for (k, v) in nodes_obj {
                nodes.insert(k.clone(), point(v)?);
            }
            let root = input["root"]
                .as_str()
                .ok_or_else(|| err("root required"))?
                .to_string();
            if !nodes.contains_key(&root) {
                return Err(err("root not in nodes"));
            }
            let path_weight = num_or(input, "path_weight", 0.2)?;
            let edges = input["edges"]
                .as_array()
                .ok_or_else(|| err("edges array required"))?;
            let mut adj: std::collections::HashMap<String, Vec<String>> =
                nodes.keys().map(|k| (k.clone(), Vec::new())).collect();
            let mut material = 0.0f64;
            for e in edges {
                let pair = e
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| err("edge must be [a, b]"))?;
                let a = pair[0]
                    .as_str()
                    .ok_or_else(|| err("edge endpoints must be names"))?;
                let b = pair[1]
                    .as_str()
                    .ok_or_else(|| err("edge endpoints must be names"))?;
                let (pa, pb) = (
                    nodes
                        .get(a)
                        .ok_or_else(|| err("edge endpoint not in nodes"))?,
                    nodes
                        .get(b)
                        .ok_or_else(|| err("edge endpoint not in nodes"))?,
                );
                adj.get_mut(a).unwrap().push(b.to_string());
                adj.get_mut(b).unwrap().push(a.to_string());
                material += length(*pa, *pb);
            }
            // Python DFS: stack pop, dist insertion order = discovery order.
            let mut dist: Vec<(String, f64)> = vec![(root.clone(), 0.0)];
            let mut stack = vec![root.clone()];
            while let Some(a) = stack.pop() {
                let da = dist.iter().find(|(k, _)| *k == a).unwrap().1;
                for b in adj[&a].clone() {
                    if !dist.iter().any(|(k, _)| *k == b) {
                        let d = da + length(nodes[&a], nodes[&b]);
                        dist.push((b.clone(), d));
                        stack.push(b);
                    }
                }
            }
            let path_sum: f64 = dist.iter().map(|(_, d)| d).sum();
            Ok(
                serde_json::json!({"cost": material + path_weight * path_sum,
                "material": material, "path_sum": path_sum,
                "n_nodes": nodes.len(), "n_reached": dist.len(),
                "distances": dist.iter().map(|(k, d)| (k.clone(), *d))
                    .collect::<std::collections::HashMap<_, _>>()}),
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "mincost-tree".to_string(),
        codon: "mt".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference minimum-cost tree scoring organelle (ALGOS minimum_cost_tree.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "length".to_string(),
                description: "Euclidean length between two points".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["a", "b"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tree_cost".to_string(),
                description: "Material length + path_weight * root-path lengths (DFS)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes", "edges", "root"]}),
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
