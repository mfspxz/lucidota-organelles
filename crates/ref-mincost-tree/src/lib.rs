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
            // than silently accept the rounded value (wave67).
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
    if input[key].as_u64().is_some_and(|u| u > (1u64 << 53))
        || input[key]
            .as_i64()
            .is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err("integer beyond exact f64 range"));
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

fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

/// Wave101: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}
pub fn length(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn finite(v: f64, what: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(err(format!("{what} overflowed to non-finite")))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "length" => {
            check_fields(input, &["a", "b"], "input")?;
            Ok(serde_json::json!({"length": finite(
            length(point(&input["a"])?, point(&input["b"])?),
            "length",
        )?}))
        }
        "tree_cost" => {
            check_fields(input, &["nodes", "edges", "root", "path_weight"], "input")?;
            // Optional first: mistyped path_weight must not be
            // masked by nodes/root errors (wave67).
            let path_weight = num_or(input, "path_weight", 0.2)?;
            if path_weight < 0.0 {
                return Err(err("path_weight must be non-negative"));
            }
            let nodes_obj = input["nodes"]
                .as_object()
                .ok_or_else(|| err("nodes object required"))?;
            if nodes_obj.len() > 100_000 {
                return Err(err("nodes exceeds 100000"));
            }
            // Wave101: invisible/bidi/unbounded names minted lookalike
            // nodes beside the plain name (padded already refused).
            if nodes_obj.is_empty() || nodes_obj.keys().any(|k| !canonical_id(k)) {
                return Err(err("nodes must be non-empty with canonical names"));
            }
            // Wave101: names are cloned into the node map, adjacency,
            // seen-set, distances and output; total text was unbounded.
            if nodes_obj.keys().map(|k| k.len()).sum::<usize>() > 10_000_000 {
                return Err(err("node name text budget exceeded (10000000 bytes)"));
            }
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
            let edges = input["edges"]
                .as_array()
                .ok_or_else(|| err("edges array required"))?;
            // A tree on n nodes has exactly n-1 edges; anything else is
            // a cycle and/or a disconnected forest, whose partial DFS
            // cost must not pass as a tree cost.
            if edges.len() + 1 != nodes.len() {
                return Err(err("edges must form a tree (n_nodes - 1 edges)"));
            }
            let mut adj: std::collections::HashMap<String, Vec<String>> =
                nodes.keys().map(|k| (k.clone(), Vec::new())).collect();
            let mut seen: std::collections::HashSet<(String, String)> =
                std::collections::HashSet::new();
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
                if a == b {
                    return Err(err("self-loop edge is not a tree edge"));
                }
                let key = if a < b {
                    (a.to_string(), b.to_string())
                } else {
                    (b.to_string(), a.to_string())
                };
                if !seen.insert(key) {
                    return Err(err("duplicate edge"));
                }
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
                material = finite(material + length(*pa, *pb), "material")?;
            }
            // Python DFS: stack pop, dist insertion order = discovery order.
            let mut dist: Vec<(String, f64)> = vec![(root.clone(), 0.0)];
            let mut dist_idx: std::collections::HashMap<String, usize> =
                std::collections::HashMap::from([(root.clone(), 0usize)]);
            let mut stack = vec![root.clone()];
            while let Some(a) = stack.pop() {
                let da = dist[dist_idx[&a]].1;
                for b in adj[&a].clone() {
                    if !dist_idx.contains_key(&b) {
                        let d = finite(da + length(nodes[&a], nodes[&b]), "distance")?;
                        dist_idx.insert(b.clone(), dist.len());
                        dist.push((b.clone(), d));
                        stack.push(b);
                    }
                }
            }
            if dist.len() != nodes.len() {
                return Err(err("nodes are disconnected from root"));
            }
            let path_sum = finite(dist.iter().map(|(_, d)| d).sum(), "path_sum")?;
            let cost = finite(material + path_weight * path_sum, "cost")?;
            Ok(serde_json::json!({"cost": cost,
                "material": material, "path_sum": path_sum,
                "n_nodes": nodes.len(), "n_reached": dist.len(),
                "distances": dist.iter().map(|(k, d)| (k.clone(), *d))
                    .collect::<std::collections::HashMap<_, _>>()}))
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},"b":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tree_cost".to_string(),
                description: "Material length + path_weight * root-path lengths (DFS)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","edges","root"],"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}},"edges":{"type":"array","maxItems":100000,"items":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096},"minItems":2,"maxItems":2}},"root":{"type":"string","minLength":1,"maxLength":4096},"path_weight":{"type":"number","minimum":0}}}),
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
