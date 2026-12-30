//! ref-evolved-caputo-tree (codon `et`) — exact port of
//! remote-migrations/diogenes/ALGOS/evolved/GAUNTLET_SURVIVORS/gen1_hybrid_caputo_fractional_minimum_cost_tree_m35_s7.py
//! (batch8 lane Z). ReadOnly, Proven.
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

fn gamma_lanczos(z0: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if z0 < 0.5 {
        return std::f64::consts::PI
            / ((std::f64::consts::PI * z0).sin() * gamma_lanczos(1.0 - z0));
    }
    let z = z0 - 1.0;
    let mut x = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        x += c / (z + i as f64);
    }
    let t = z + 7.5;
    (2.0 * std::f64::consts::PI).sqrt() * t.powf(z + 0.5) * (-t).exp() * x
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
fn padded(s: &str) -> bool {
    s.trim() != s
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn nz_vec(v: Vec<f64>) -> Vec<f64> {
    v.into_iter().map(nz).collect()
}

fn caputo_weights(num_steps: usize, alpha: f64) -> Result<Vec<f64>, OrganelleError> {
    if !(alpha > 0.0 && alpha <= 1.0) {
        return Err(err("alpha must be in (0, 1]."));
    }
    if num_steps == 0 {
        return Ok(Vec::new());
    }
    let t = (num_steps - 1) as f64;
    // Gamma(alpha) factor cancels in normalization; omitting it keeps
    // tiny alpha finite instead of phi/inf = 0 -> 0/0 = NaN weights.
    let phi: Vec<f64> = (0..num_steps)
        .map(|k| (t - k as f64).max(1e-12).powf(alpha - 1.0))
        .collect();
    let sum: f64 = phi.iter().sum();
    if !sum.is_finite() || sum <= 0.0 || phi.iter().any(|v| !v.is_finite()) {
        return Err(err("weights not finite"));
    }
    Ok(nz_vec(phi.iter().map(|v| v / sum).collect()))
}
fn contributions(input: &Value) -> Result<(Vec<f64>, Vec<f64>), OrganelleError> {
    let nodes = input["nodes"]
        .as_object()
        .ok_or_else(|| err("nodes required"))?;
    let node_pt = |name: &str| -> Result<(f64, f64), OrganelleError> { point(&nodes[name]) };
    let root = text_of(input, "root")?;
    if root.trim().is_empty() || !nodes.contains_key(&root) {
        return Err(err("root must name a node"));
    }
    if nodes.len() > 10_000 {
        return Err(err("nodes capped at 10000"));
    }
    if root.trim().is_empty() || padded(&root) {
        return Err(err("root must be non-blank unpadded"));
    }
    for (name, pt) in nodes {
        if name.trim().is_empty() || padded(name) {
            return Err(err("node names must be non-blank unpadded"));
        }
        point(pt)?;
    }
    let path_weight = num_or(input, "path_weight", 0.2)?;
    if path_weight < 0.0 {
        return Err(err("path_weight must be >= 0"));
    }
    let edges = input["edge_sequence"]
        .as_array()
        .ok_or_else(|| err("edge_sequence required"))?;
    if edges.len() > 10_000 {
        return Err(err("edge_sequence capped at 10000"));
    }
    if edges.len().saturating_mul(nodes.len()) > 10_000_000 {
        return Err(err("contributions work exceeds 10000000"));
    }
    let mut adj: std::collections::BTreeMap<String, Vec<String>> =
        nodes.keys().map(|k| (k.clone(), Vec::new())).collect();
    let (mut material, mut path) = (Vec::new(), Vec::new());
    for e in edges {
        let pair = e
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| err("edge must be [a, b]"))?;
        let (a, b) = (
            pair[0].as_str().unwrap_or("").to_string(),
            pair[1].as_str().unwrap_or("").to_string(),
        );
        if a.trim().is_empty()
            || b.trim().is_empty()
            || padded(&a)
            || padded(&b)
            || a == b
            || !nodes.contains_key(&a)
            || !nodes.contains_key(&b)
        {
            return Err(err("edge endpoints must be distinct known nodes"));
        }
        let (pa, pb) = (node_pt(&a)?, node_pt(&b)?);
        let m = (pa.0 - pb.0).hypot(pa.1 - pb.1);
        if !m.is_finite() {
            return Err(err("edge length not finite"));
        }
        material.push(m);
        adj.entry(a.clone()).or_default().push(b.clone());
        adj.entry(b.clone()).or_default().push(a.clone());
        let mut dist: std::collections::BTreeMap<String, f64> =
            [(root.clone(), 0.0)].into_iter().collect();
        let mut queue: std::collections::VecDeque<String> = [root.clone()].into_iter().collect();
        while let Some(cur) = queue.pop_front() {
            for nb in adj.get(&cur).cloned().unwrap_or_default() {
                if !dist.contains_key(&nb) {
                    let (pc, pn) = (node_pt(&cur)?, node_pt(&nb)?);
                    dist.insert(nb.clone(), dist[&cur] + (pc.0 - pn.0).hypot(pc.1 - pn.1));
                    queue.push_back(nb);
                }
            }
        }
        let pv = path_weight * dist.values().sum::<f64>();
        if !pv.is_finite() {
            return Err(err("path contribution not finite"));
        }
        path.push(pv);
    }
    Ok((nz_vec(material), nz_vec(path)))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "gamma" => &["z"],
        "weights" => &["num_steps", "alpha"],
        "contributions" => &["nodes", "edge_sequence", "root", "path_weight"],
        "cost" => &["nodes", "edge_sequence", "root", "path_weight", "alpha"],
        "derivative" => &["values", "alpha", "dt", "window_size"],
        _ => return Err(OrganelleError::new("not_found", format!("unknown op {op}"))),
    };
    check_fields(input, allowed)?;
    match op {
        "gamma" => {
            let z = num(input, "z")?;
            if z <= 0.0 && z == z.trunc() {
                return Err(err("gamma has poles at non-positive integers"));
            }
            let g = gamma_lanczos(z);
            if !g.is_finite() {
                return Err(err("gamma result not finite"));
            }
            Ok(serde_json::json!({"gamma": nz(g)}))
        }
        "weights" => {
            let n = input["num_steps"]
                .as_u64()
                .ok_or_else(|| err("num_steps required (non-negative integer)"))?;
            if n > 100_000 {
                return Err(err("num_steps capped at 100000"));
            }
            Ok(serde_json::json!({"weights": caputo_weights(n as usize, num(input, "alpha")?)?}))
        }
        "contributions" => {
            let (m, p) = contributions(input)?;
            Ok(serde_json::json!({"material": m, "path": p}))
        }
        "cost" => {
            let alpha = num_or(input, "alpha", 0.5)?;
            if !(alpha > 0.0 && alpha <= 1.0) {
                return Err(err("alpha must be in (0, 1]."));
            }
            let (m, p) = contributions(input)?;
            if m.is_empty() {
                return Ok(serde_json::json!({"cost": 0.0}));
            }
            let w = caputo_weights(m.len(), alpha)?;
            let total: f64 = w
                .iter()
                .zip(&m)
                .zip(&p)
                .map(|((wi, mi), pi)| wi * (mi + pi))
                .sum();
            if !total.is_finite() {
                return Err(err("cost not finite"));
            }
            Ok(serde_json::json!({"cost": nz(total)}))
        }
        "derivative" => {
            let values = f64_list(&input["values"])?;
            if values.len() > 10_000 {
                return Err(err("values capped at 10000"));
            }
            let alpha = num(input, "alpha")?;
            let dt = num_or(input, "dt", 1.0)?;
            if dt <= 0.0 {
                return Err(err("dt must be > 0"));
            }
            if !(alpha > 0.0 && alpha <= 1.0) {
                return Err(err("alpha must be in (0, 1]."));
            }
            let window = match input.get("window_size") {
                None => None,
                Some(v) => Some(
                    v.as_i64()
                        .filter(|w| *w >= 1)
                        .ok_or_else(|| err("window_size must be a positive integer"))?,
                ),
            };
            if alpha < 1.0 {
                let span = window.map_or(values.len(), |w| (w as usize).min(values.len()));
                if values.len().saturating_mul(span) > 10_000_000 {
                    return Err(err("derivative work exceeds 10000000"));
                }
            }
            if values.is_empty() {
                return Ok(serde_json::json!({"derivative": []}));
            }
            if alpha == 1.0 {
                // Order-1 Caputo derivative is the ordinary first difference;
                // the fractional formula degenerates (Gamma(0) pole) to zeros.
                let mut deriv = vec![0.0];
                for i in 1..values.len() {
                    let d = (values[i] - values[i - 1]) / dt;
                    if !d.is_finite() {
                        return Err(err("derivative not finite"));
                    }
                    deriv.push(d);
                }
                return Ok(serde_json::json!({"derivative": nz_vec(deriv)}));
            }
            let gamma_val = gamma_lanczos(1.0 - alpha);
            let mut deriv = vec![0.0];
            for i in 1..values.len() {
                let start = match window {
                    None => 0,
                    Some(w) => (i as i64 - w).max(0) as usize,
                };
                let mut accum = 0.0;
                for j in start..i {
                    let d1 = ((i - j) as f64).max(1e-12);
                    let d0 = ((i - j - 1) as f64).max(1e-12);
                    accum += (d1.powf(-alpha) - d0.powf(-alpha)) * (values[j + 1] - values[j]);
                }
                let d = accum / (gamma_val * dt.powf(alpha));
                if !d.is_finite() {
                    return Err(err("derivative not finite"));
                }
                deriv.push(d);
            }
            Ok(serde_json::json!({"derivative": nz_vec(deriv)}))
        }
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "evolved-caputo-tree".to_string(), codon: "et".to_string(),
        version: "1.0.0".to_string(), description: "Reference evolved Caputo fractional tree organelle (ALGOS evolved gen1 hybrid caputo/min-cost-tree port)".to_string(),
        contracts: vec![Contract { op: "gamma".to_string(), description: "Lanczos Gamma(z)".to_string(), input_schema: serde_json::json!({"type":"object","required":["z"]}), mutation_class: None, required_capability: None },
Contract { op: "weights".to_string(), description: "Normalized Caputo kernel weights".to_string(), input_schema: serde_json::json!({"type":"object","required":["num_steps", "alpha"]}), mutation_class: None, required_capability: None },
Contract { op: "contributions".to_string(), description: "Incremental material/path contributions".to_string(), input_schema: serde_json::json!({"type":"object","required":["nodes", "edge_sequence", "root"]}), mutation_class: None, required_capability: None },
Contract { op: "cost".to_string(), description: "Fractional tree cost".to_string(), input_schema: serde_json::json!({"type":"object","required":["nodes", "edge_sequence", "root"]}), mutation_class: None, required_capability: None },
Contract { op: "derivative".to_string(), description: "Discrete Caputo derivative".to_string(), input_schema: serde_json::json!({"type":"object","required":["values", "alpha"]}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
