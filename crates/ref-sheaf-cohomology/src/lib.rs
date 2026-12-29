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

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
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
    if let Some(obj) = input["node_dims"].as_object() {
        for (k, v) in obj {
            let d = v
                .as_i64()
                .ok_or_else(|| err("node_dims integers required"))?;
            if !(0..=100_000).contains(&d) {
                return Err(err("node_dims must be in 0..=100000"));
            }
            dims.insert(k.clone(), d as usize);
            if !nodes.contains(k) {
                nodes.push(k.clone());
            }
        }
    }
    if nodes.iter().any(|n| !dims.contains_key(n)) {
        return Err(err("nodes must all appear in node_dims"));
    }
    let mut edges = Vec::new();
    for e in input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?
    {
        let pair = str_list(e)?;
        if pair.len() != 2 {
            return Err(err("edges are [u, v] pairs"));
        }
        edges.push((pair[0].clone(), pair[1].clone()));
    }
    let mut restrictions = BTreeMap::new();
    for r in input["restrictions"]
        .as_array()
        .ok_or_else(|| err("restrictions required"))?
    {
        let pair = str_list(&r["edge"])?;
        if pair.len() != 2 {
            return Err(err("restriction edge is [u, v] pair"));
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
        }
        Ok(delta)
    }
    fn residual(&self, input: &Value) -> Result<Vec<f64>, OrganelleError> {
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
        Ok(matvec(&self.coboundary()?, &s))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "coboundary" => Ok(serde_json::json!({"delta":
            sheaf_of(input)?.coboundary()?})),
        "residual" => Ok(serde_json::json!({"residual":
            sheaf_of(input)?.residual(input)?})),
        "inconsistency" => {
            let sh = sheaf_of(input)?;
            let residual = sh.residual(input)?;
            let tol = num_or(input, "tol", 1e-9)?;
            let mut pos = 0;
            let mut bad = Vec::new();
            for e in &sh.edges {
                let d = sh.edge_dim(&e.0, &e.1)?;
                let n = norm(&residual[pos..pos + d]);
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
                    .unwrap()
            });
            Ok(
                serde_json::json!({"global_inconsistency": dot(&residual, &residual),
                "residual": residual, "inconsistent_edges": bad}),
            )
        }
        "identity" => {
            let dim = input["dim"].as_i64().ok_or_else(|| err("dim required"))?;
            if !(0..=1024).contains(&dim) {
                return Err(err("dim must be in 0..=1024"));
            }
            let adj = input["adj"]
                .as_object()
                .ok_or_else(|| err("adj object required"))?;
            let mut all_nodes: Vec<String> = adj.keys().cloned().collect();
            all_nodes.sort();
            let mut seen: Vec<(String, String)> = Vec::new();
            let mut edge_list: Vec<(String, String)> = Vec::new();
            for u in &all_nodes {
                for v in str_list(&adj[u])? {
                    let key = if u < &v {
                        (u.clone(), v.clone())
                    } else {
                        (v.clone(), u.clone())
                    };
                    if !seen.contains(&key) {
                        seen.push(key);
                        edge_list.push((u.clone(), v.clone()));
                    }
                }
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
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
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
