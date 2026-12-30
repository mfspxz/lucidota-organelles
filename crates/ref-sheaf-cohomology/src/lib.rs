//! ref-sheaf-cohomology (codon `sc`) — exact port of
//! remote-migrations/diogenes/ALGOS/sheaf_cohomology.py
//! (batch7 lane X). ReadOnly, Proven.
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {k}")));
        }
    }
    Ok(())
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn finite(x: f64, what: &str) -> Result<f64, OrganelleError> {
    if x.is_finite() {
        Ok(nz(x))
    } else {
        Err(err(format!("{what} not finite")))
    }
}
fn clean(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s.trim() != s {
        return Err(err(format!("{what} must be non-blank and unpadded")));
    }
    Ok(())
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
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

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 rows"));
    }
    let mut total = 0usize;
    for r in rows {
        total += r.as_array().map_or(0, |a| a.len());
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    rows.iter().map(f64_list).collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("string array required"))?;
    if a.len() > 100_000 {
        return Err(err("string array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            x.as_str()
                .filter(|s| s.chars().count() <= 1_000_000)
                .map(String::from)
                .ok_or_else(|| err("string array required (each <= 1000000 chars)"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

use std::collections::BTreeMap;
type RestrictionMaps = BTreeMap<(String, String), (Vec<Vec<f64>>, Vec<Vec<f64>>)>;
struct Sheaf {
    nodes: Vec<String>,
    dims: BTreeMap<String, usize>,
    edges: Vec<(String, String)>,
    restrictions: RestrictionMaps,
}
fn sheaf_of(input: &Value) -> Result<Sheaf, OrganelleError> {
    let mut dims = BTreeMap::new();
    let mut nodes = Vec::new();
    // node order: caller-supplied "nodes" list wins (Python dict order);
    // else sorted keys (JSON object order is sorted in serde_json).
    if input.get("nodes").is_some() {
        nodes = str_list(&input["nodes"])?;
    }
    let mut seen_nodes = std::collections::HashSet::new();
    for n in &nodes {
        clean(n, "node")?;
        if !seen_nodes.insert(n.clone()) {
            return Err(err("duplicate node"));
        }
    }
    if let Some(nd) = input.get("node_dims") {
        let obj = nd
            .as_object()
            .ok_or_else(|| err("node_dims must be an object"))?;
        if obj.len() > 100_000 {
            return Err(err("node_dims exceeds 100000 entries"));
        }
        let mut total_dim = 0usize;
        for (k, v) in obj {
            clean(k, "node")?;
            let d = v
                .as_i64()
                .ok_or_else(|| err("node_dims integers required"))?;
            if !(0..=100_000).contains(&d) {
                return Err(err("node_dims must be in 0..=100000"));
            }
            total_dim += d as usize;
            if total_dim > 100_000 {
                return Err(err("total node dimension exceeds 100000"));
            }
            dims.insert(k.clone(), d as usize);
            if seen_nodes.insert(k.clone()) {
                nodes.push(k.clone());
            }
        }
    }
    if nodes.iter().any(|n| !dims.contains_key(n)) {
        return Err(err("nodes must all appear in node_dims"));
    }
    let edge_arr = input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?;
    if edge_arr.len() > 100_000 {
        return Err(err("edges exceeds 100000 entries"));
    }
    let mut edges = Vec::new();
    let mut seen_edges = std::collections::HashSet::new();
    for e in edge_arr {
        let pair = str_list(e)?;
        if pair.len() != 2 {
            return Err(err("edges are [u, v] pairs"));
        }
        clean(&pair[0], "edge endpoint")?;
        clean(&pair[1], "edge endpoint")?;
        if pair[0] == pair[1] {
            return Err(err("self-loop edges are not allowed"));
        }
        let key = if pair[0] < pair[1] {
            (pair[0].clone(), pair[1].clone())
        } else {
            (pair[1].clone(), pair[0].clone())
        };
        if !seen_edges.insert(key) {
            return Err(err("duplicate edge"));
        }
        edges.push((pair[0].clone(), pair[1].clone()));
    }
    let restriction_arr = input["restrictions"]
        .as_array()
        .ok_or_else(|| err("restrictions required"))?;
    if restriction_arr.len() > 100_000 {
        return Err(err("restrictions exceeds 100000 entries"));
    }
    let mut restrictions = BTreeMap::new();
    let mut seen_restrictions = std::collections::HashSet::new();
    for r in restriction_arr {
        check_fields(r, &["edge", "src_map", "dst_map"])?;
        let pair = str_list(&r["edge"])?;
        if pair.len() != 2 {
            return Err(err("restriction edge is [u, v] pair"));
        }
        clean(&pair[0], "edge endpoint")?;
        clean(&pair[1], "edge endpoint")?;
        if pair[0] == pair[1] {
            return Err(err("self-loop edges are not allowed"));
        }
        let key = if pair[0] < pair[1] {
            (pair[0].clone(), pair[1].clone())
        } else {
            (pair[1].clone(), pair[0].clone())
        };
        if !seen_edges.contains(&key) {
            return Err(err("restriction for unknown edge"));
        }
        if !seen_restrictions.insert(key) {
            return Err(err("duplicate restriction"));
        }
        restrictions.insert(
            (pair[0].clone(), pair[1].clone()),
            (matrix(&r["src_map"])?, matrix(&r["dst_map"])?),
        );
    }
    Ok(Sheaf {
        nodes,
        dims,
        edges,
        restrictions,
    })
}
impl Sheaf {
    fn edge_dim(&self, u: &str, v: &str) -> Result<usize, OrganelleError> {
        if let Some((src, _)) = self.restrictions.get(&(u.into(), v.into())) {
            return Ok(src.len());
        }
        if let Some((_, dst)) = self.restrictions.get(&(v.into(), u.into())) {
            return Ok(dst.len());
        }
        Err(err(format!("No restriction map for edge ({u}, {v})")))
    }
    fn coboundary(&self) -> Result<Vec<Vec<f64>>, OrganelleError> {
        let mut c0_off = BTreeMap::new();
        let mut pos = 0;
        for n in &self.nodes {
            c0_off.insert(n.clone(), pos);
            pos += self.dims[n];
        }
        let c0_dim = pos;
        let mut c1_off = BTreeMap::new();
        pos = 0;
        for e in &self.edges {
            let d = self.edge_dim(&e.0, &e.1)?;
            c1_off.insert(e.clone(), (pos, d));
            pos += d;
        }
        for (u, v) in &self.edges {
            if !self.dims.contains_key(u) || !self.dims.contains_key(v) {
                return Err(err(format!("edge node missing from node_dims ({u}, {v})")));
            }
        }
        if pos.saturating_mul(c0_dim) > 10_000_000 {
            return Err(err("coboundary exceeds 10000000 elements"));
        }
        let mut delta = vec![vec![0.0; c0_dim]; pos];
        for (u, v) in &self.edges {
            let (row_start, d_e) = c1_off[&(u.clone(), v.clone())];
            let (src_map, dst_map) =
                if let Some((s, d)) = self.restrictions.get(&(u.clone(), v.clone())) {
                    (s.clone(), d.clone())
                } else {
                    let (d, s) = &self.restrictions[&(v.clone(), u.clone())];
                    (s.clone(), d.clone())
                };
            if src_map.len() != d_e
                || dst_map.len() != d_e
                || src_map.iter().any(|r| r.len() != self.dims[u])
                || dst_map.iter().any(|r| r.len() != self.dims[v])
            {
                return Err(err(format!(
                    "restriction map shape incompatible with edge ({u}, {v})"
                )));
            }
            for i in 0..d_e {
                for j in 0..self.dims[u] {
                    delta[row_start + i][c0_off[u] + j] -= src_map[i][j];
                }
                for j in 0..self.dims[v] {
                    delta[row_start + i][c0_off[v] + j] += dst_map[i][j];
                }
            }
            for row in delta.iter_mut().skip(row_start).take(d_e) {
                for x in row.iter_mut() {
                    *x = nz(*x);
                }
            }
        }
        Ok(delta)
    }
    fn residual(&self, input: &Value) -> Result<Vec<f64>, OrganelleError> {
        if let Some(sec) = input.get("sections") {
            let obj = sec
                .as_object()
                .ok_or_else(|| err("sections must be an object"))?;
            for k in obj.keys() {
                if !self.dims.contains_key(k) {
                    return Err(err(format!("section for unknown node {k}")));
                }
            }
        }
        let mut s = Vec::new();
        for n in &self.nodes {
            if input["sections"].get(n).is_some() {
                let sec = f64_list(&input["sections"][n])?;
                if sec.len() != self.dims[n] {
                    return Err(err(format!("section size does not match node dim ({n})")));
                }
                s.extend(sec);
            } else {
                s.extend(vec![0.0; self.dims[n]]);
            }
        }
        matvec(&self.coboundary()?, &s)
            .into_iter()
            .map(|x| finite(x, "residual"))
            .collect()
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "coboundary" => check_fields(input, &["nodes", "node_dims", "edges", "restrictions"])?,
        "residual" => check_fields(
            input,
            &["nodes", "node_dims", "edges", "restrictions", "sections"],
        )?,
        "inconsistency" => check_fields(
            input,
            &[
                "nodes",
                "node_dims",
                "edges",
                "restrictions",
                "sections",
                "tol",
            ],
        )?,
        "identity" => check_fields(input, &["dim", "adj"])?,
        _ => return Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
    match op {
        "coboundary" => Ok(serde_json::json!({"delta":
            sheaf_of(input)?.coboundary()?})),
        "residual" => Ok(serde_json::json!({"residual":
            sheaf_of(input)?.residual(input)?})),
        "inconsistency" => {
            let sh = sheaf_of(input)?;
            let residual = sh.residual(input)?;
            let tol = num_or(input, "tol", 1e-9)?;
            if tol < 0.0 {
                return Err(err("tol must be >= 0"));
            }
            let mut pos = 0;
            let mut bad = Vec::new();
            for e in &sh.edges {
                let d = sh.edge_dim(&e.0, &e.1)?;
                let n = finite(norm(&residual[pos..pos + d]), "edge norm")?;
                if n > tol {
                    bad.push(serde_json::json!({"edge": [e.0, e.1], "norm": n}));
                }
                pos += d;
            }
            bad.sort_by(|a, b| {
                b["norm"]
                    .as_f64()
                    .unwrap()
                    .partial_cmp(&a["norm"].as_f64().unwrap())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            Ok(serde_json::json!({"global_inconsistency":
                    finite(dot(&residual, &residual), "global_inconsistency")?,
                "residual": residual, "inconsistent_edges": bad}))
        }
        "identity" => {
            let dim = input["dim"].as_i64().ok_or_else(|| err("dim required"))?;
            if !(0..=1024).contains(&dim) {
                return Err(err("dim must be in 0..=1024"));
            }
            let adj = input["adj"]
                .as_object()
                .ok_or_else(|| err("adj object required"))?;
            if adj.len() > 100_000 {
                return Err(err("adj exceeds 100000 nodes"));
            }
            for k in adj.keys() {
                clean(k, "node")?;
            }
            let mut all_nodes: Vec<String> = adj.keys().cloned().collect();
            all_nodes.sort();
            let mut seen = std::collections::HashSet::new();
            let mut edge_list: Vec<(String, String)> = Vec::new();
            for u in &all_nodes {
                for v in str_list(&adj[u])? {
                    clean(&v, "node")?;
                    if &v == u {
                        return Err(err("self-loop edges are not allowed"));
                    }
                    if !adj.contains_key(&v) {
                        return Err(err(format!("adj neighbor missing from adj ({v})")));
                    }
                    let key = if u < &v {
                        (u.clone(), v.clone())
                    } else {
                        (v.clone(), u.clone())
                    };
                    if seen.insert(key) {
                        edge_list.push((u.clone(), v.clone()));
                    }
                }
            }
            if edge_list.len() > 100_000 {
                return Err(err("edges exceeds 100000 entries"));
            }
            let dim_usize = dim as usize;
            if edge_list
                .len()
                .saturating_mul(dim_usize)
                .saturating_mul(dim_usize)
                > 10_000_000
                || edge_list
                    .len()
                    .saturating_mul(dim_usize)
                    .saturating_mul(adj.len())
                    .saturating_mul(dim_usize)
                    > 10_000_000
            {
                return Err(err("identity sheaf work exceeds 10000000"));
            }
            let eye: Vec<Vec<f64>> = (0..dim)
                .map(|i| (0..dim).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
                .collect();
            // node_dims insertion order = adj order in Python; sorted here.
            let sh = Sheaf {
                nodes: adj.keys().cloned().collect(),
                dims: adj.keys().map(|k| (k.clone(), dim as usize)).collect(),
                edges: edge_list.clone(),
                restrictions: edge_list
                    .iter()
                    .map(|e| (e.clone(), (eye.clone(), eye.clone())))
                    .collect(),
            };
            Ok(serde_json::json!({"edges": edge_list,
                "delta": sh.coboundary()?}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "sheaf-cohomology".to_string(),
        codon: "sc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference sheaf cohomology organelle (ALGOS sheaf_cohomology.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "coboundary".to_string(),
                description: "Coboundary operator delta".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["node_dims", "edges", "restrictions"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "residual".to_string(),
                description: "Consistency residual delta@s".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["node_dims", "edges", "restrictions", "sections"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "inconsistency".to_string(),
                description: "Global inconsistency + inconsistent edges".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["node_dims", "edges", "restrictions", "sections"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "identity".to_string(),
                description: "Identity sheaf from adjacency".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["adj", "dim"]}),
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
