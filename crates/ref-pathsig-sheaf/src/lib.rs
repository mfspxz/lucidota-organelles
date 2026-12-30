//! ref-pathsig-sheaf (codon `pz`) — exact port of
//! remote-migrations/diogenes/ALGOS/pathsig_sheaf_restriction.py
//! (batch6 lane S). ReadOnly, Proven.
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

fn finite_vec(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} not finite")));
    }
    Ok(())
}
fn finite_mat(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    for r in m {
        finite_vec(r, what)?;
    }
    Ok(())
}
fn nz_vec(v: &[f64]) -> Vec<f64> {
    v.iter().map(|x| nz(*x)).collect()
}
fn nz_mat(m: &[Vec<f64>]) -> Vec<Vec<f64>> {
    m.iter().map(|r| nz_vec(r)).collect()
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
    let m: Vec<Vec<f64>> = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect::<Result<_, _>>()?;
    if m.len() > 100_000 || m.iter().map(|r| r.len()).sum::<usize>() > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    Ok(m)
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

fn rectangular(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    if let Some(first) = m.first() {
        if m.iter().any(|r| r.len() != first.len()) {
            return Err(err(format!("{what} rows must all have the same length")));
        }
    }
    Ok(())
}
fn lead_lag(path: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    for t in 0..path.len().saturating_sub(1) {
        out.push([path[t].clone(), path[t].clone()].concat());
        out.push([path[t + 1].clone(), path[t].clone()].concat());
    }
    if let Some(last) = path.last() {
        out.push([last.clone(), last.clone()].concat());
    }
    out
}
fn signature(path: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    // Source: accumulators[1] += (path[t-1]-path[0]) * increments[t-1]
    // elementwise (d,), broadcast-added to (d,d) rows. Ported exactly.
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    let mut level1 = vec![0.0; d];
    let mut level2 = vec![vec![0.0; d]; d];
    for t in 1..path.len() {
        let dx: Vec<f64> = path[t]
            .iter()
            .zip(&path[t - 1])
            .map(|(a, b)| a - b)
            .collect();
        for i in 0..d {
            level1[i] += dx[i];
        }
        let row: Vec<f64> = (0..d)
            .map(|i| (path[t - 1][i] - path[0][i]) * dx[i])
            .collect();
        for r in level2.iter_mut() {
            for i in 0..d {
                r[i] += row[i];
            }
        }
    }
    (level1, level2)
}
fn energy(xi: &[f64], m: &[Vec<f64>], beta: f64) -> f64 {
    let scores: Vec<f64> = m
        .iter()
        .map(|row| beta * row.iter().zip(xi).map(|(a, b)| a * b).sum::<f64>())
        .collect();
    let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let lse = mx + scores.iter().map(|s| (s - mx).exp()).sum::<f64>().ln();
    -lse / beta + 0.5 * xi.iter().map(|x| x * x).sum::<f64>()
}
fn check_path(path: &[Vec<f64>]) -> Result<usize, OrganelleError> {
    // Empty path is preserved semantics (wave9 lead_lag_exact);
    // zero-dimension rows are vacuous and rejected.
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    if !path.is_empty() && d == 0 {
        return Err(err("path rows must be non-empty"));
    }
    if path.len().saturating_mul(d).saturating_mul(d) > 10_000_000 {
        return Err(err("path signature work exceeds cap"));
    }
    Ok(d)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "energy" => &["xi", "M", "beta"],
        "lead_lag" => &["path"],
        "signature" => &["path"],
        "hybrid_update" => &["section", "M", "path", "beta"],
        "update_restriction" => &["src_map", "dst_map", "section", "path"],
        "validate_restriction" => &["node_dims", "edge", "src_map", "dst_map"],
        _ => return Err(OrganelleError::new("not_found", format!("unknown op {op}"))),
    };
    check_fields(input, allowed)?;
    match op {
        "energy" => {
            let xi = f64_list(&input["xi"])?;
            if xi.is_empty() {
                return Err(err("xi must be non-empty"));
            }
            let m = matrix(&input["M"])?;
            rectangular(&m, "M")?;
            if m.is_empty() || m.iter().any(|r| r.len() != xi.len()) {
                return Err(err("M rows must match xi length and be non-empty"));
            }
            let beta = num_or(input, "beta", 1.0)?;
            if beta <= 0.0 {
                return Err(err("beta must be > 0"));
            }
            let scores: Vec<f64> = m
                .iter()
                .map(|row| beta * row.iter().zip(&xi).map(|(a, b)| a * b).sum::<f64>())
                .collect();
            finite_vec(&scores, "scores")?;
            let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let exps: Vec<f64> = scores.iter().map(|s| (s - mx).exp()).collect();
            let sum: f64 = exps.iter().sum();
            let e = energy(&xi, &m, beta);
            let lse = mx + sum.ln();
            let softmax: Vec<f64> = exps.iter().map(|e| nz(e / sum)).collect();
            if !e.is_finite() || !lse.is_finite() {
                return Err(err("energy/lse not finite"));
            }
            finite_vec(&softmax, "softmax")?;
            Ok(serde_json::json!({"energy": nz(e),
                "softmax": softmax,
                "lse": nz(lse) }))
        }
        "lead_lag" => {
            let path = matrix(&input["path"])?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            Ok(serde_json::json!({"path": nz_mat(&lead_lag(&path))}))
        }
        "signature" => {
            let path = matrix(&input["path"])?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            let (l1, l2) = signature(&path);
            let level1_direct: Vec<f64> = match (path.first(), path.last()) {
                (Some(a), Some(b)) => b.iter().zip(a).map(|(x, y)| x - y).collect(),
                _ => vec![],
            };
            // signature_level2: running.T @ increments (true matrix form)
            let d = path.first().map(|r| r.len()).unwrap_or(0);
            let mut s2 = vec![vec![0.0; d]; d];
            for t in 1..path.len() {
                for i in 0..d {
                    for j in 0..d {
                        s2[i][j] += (path[t - 1][i] - path[0][i]) * (path[t][j] - path[t - 1][j]);
                    }
                }
            }
            finite_vec(&l1, "level1")?;
            finite_mat(&l2, "level2")?;
            finite_vec(&level1_direct, "signature_level1")?;
            finite_mat(&s2, "signature_level2")?;
            Ok(
                serde_json::json!({"level1": nz_vec(&l1), "level2": nz_mat(&l2),
                "signature_level1": nz_vec(&level1_direct),
                "signature_level2": nz_mat(&s2) }),
            )
        }
        "hybrid_update" => {
            let section = f64_list(&input["section"])?;
            if section.is_empty() {
                return Err(err("section must be non-empty"));
            }
            let m = matrix(&input["M"])?;
            rectangular(&m, "M")?;
            if m.is_empty() || m.iter().any(|r| r.len() != section.len()) {
                return Err(err("M rows must match section length and be non-empty"));
            }
            let beta = num_or(input, "beta", 1.0)?;
            if beta <= 0.0 {
                return Err(err("beta must be > 0"));
            }
            let e = energy(&section, &m, beta);
            if !e.is_finite() {
                return Err(err("energy not finite"));
            }
            let path = matrix(&input["path"])?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            let transformed = lead_lag(&path);
            let (sig0, _sig1) = signature(&transformed);
            // sig0 length is 2*path_dim; a mismatch silently truncated
            // the dot product via zip.
            if sig0.len() != section.len() {
                return Err(err("section length must equal 2 * path dimension"));
            }
            finite_vec(&sig0, "signature")?;
            let dot: f64 = sig0.iter().zip(&section).map(|(a, b)| a * b).sum();
            let updated: Vec<f64> = section.iter().map(|x| nz(x + dot * e)).collect();
            finite_vec(&updated, "section")?;
            Ok(serde_json::json!({"energy": nz(e),
                "section": updated }))
        }
        "update_restriction" => {
            let src = matrix(&input["src_map"])?;
            let dst = matrix(&input["dst_map"])?;
            let section = f64_list(&input["section"])?;
            rectangular(&src, "src_map")?;
            rectangular(&dst, "dst_map")?;
            let path = matrix(&input["path"])?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            let transformed = lead_lag(&path);
            let (sig0, sig1) = signature(&transformed);
            finite_vec(&sig0, "signature")?;
            finite_mat(&sig1, "signature")?;
            let flat1: Vec<f64> = sig1.iter().flatten().cloned().collect();
            // np.outer(sig, section): rows = sig entries, cols = section;
            // addition broadcasts against map shape in source only when
            // shapes match; require exact shape here.
            let add_outer = |map: &[Vec<f64>],
                             v: &[f64]|
             -> Result<Vec<Vec<f64>>, OrganelleError> {
                if map.len() != v.len() || map.iter().any(|r| r.len() != section.len()) {
                    return Err(err("outer update shape must match map shape"));
                }
                Ok(map
                    .iter()
                    .zip(v)
                    .map(|(row, vi)| row.iter().zip(&section).map(|(x, q)| x + vi * q).collect())
                    .collect())
            };
            let new_src = add_outer(&src, &sig0)?;
            let new_dst = add_outer(&dst, &flat1)?;
            finite_mat(&new_src, "src_map")?;
            finite_mat(&new_dst, "dst_map")?;
            Ok(serde_json::json!({"src_map": nz_mat(&new_src),
                                  "dst_map": nz_mat(&new_dst)}))
        }
        "validate_restriction" => {
            if input["node_dims"]
                .as_array()
                .map(|a| a.len() > 100_000)
                .unwrap_or(false)
            {
                return Err(err("node_dims exceeds 100000 entries"));
            }
            let dims: Vec<i64> = input["node_dims"]
                .as_array()
                .ok_or_else(|| err("node_dims required"))?
                .iter()
                .map(|v| {
                    v.as_i64()
                        .filter(|d| *d >= 0)
                        .ok_or_else(|| err("node_dims must be ints >= 0"))
                })
                .collect::<Result<_, _>>()?;
            let edge = input["edge"]
                .as_array()
                .ok_or_else(|| err("edge required"))?;
            if edge.len() != 2 {
                return Err(err("edge must be [u, v]"));
            }
            let idx = |x: &Value| -> Result<usize, OrganelleError> {
                let i = x
                    .as_i64()
                    .filter(|i| *i >= 0)
                    .ok_or_else(|| err("edge endpoints must be ints >= 0"))?
                    as usize;
                if i >= dims.len() {
                    return Err(err("edge endpoint out of range"));
                }
                Ok(i)
            };
            let (u, v) = (idx(&edge[0])?, idx(&edge[1])?);
            let src = matrix(&input["src_map"])?;
            let dst = matrix(&input["dst_map"])?;
            rectangular(&src, "src_map")?;
            rectangular(&dst, "dst_map")?;
            if src.first().map(|r| r.len() as i64) != Some(dims[u]) {
                return Err(err("src_map column dimension must match dim(node u)"));
            }
            if dst.first().map(|r| r.len() as i64) != Some(dims[v]) {
                return Err(err("dst_map column dimension must match dim(node v)"));
            }
            if src.len() != dst.len() {
                return Err(err("src_map and dst_map must have the same row dimension"));
            }
            Ok(serde_json::json!({"valid": true}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pathsig-sheaf".to_string(),
        codon: "pz".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference pathsig sheaf organelle (ALGOS pathsig_sheaf_restriction.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "energy".to_string(),
                description: "Dense-associative energy".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["xi", "M"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "lead_lag".to_string(),
                description: "Lead-lag transform".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "signature".to_string(),
                description: "Level1/level2 signature (source broadcast semantics)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hybrid_update".to_string(),
                description: "Hybrid section update".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["section", "M", "path"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "update_restriction".to_string(),
                description: "Restriction map update".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["src_map", "dst_map", "section", "path"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "validate_restriction".to_string(),
                description: "Restriction dimension validation".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["node_dims", "edge", "src_map", "dst_map"]}),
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
