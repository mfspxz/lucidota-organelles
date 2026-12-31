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
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required (integers <=2^53)"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number, integers <=2^53)")))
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
            let _ = k;
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn padded(s: &str) -> bool {
    s.trim() != s
}
fn exact(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
fn ident_ok(s: &str) -> bool {
    !s.trim().is_empty()
        && !padded(s)
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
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
    if !ident_ok(&root) {
        return Err(err(
            "root must be non-blank unpadded <=4096 chars, no control characters",
        ));
    }
    let mut name_chars = 0usize;
    for (name, pt) in nodes {
        if !ident_ok(name) {
            return Err(err(
                "node names must be non-blank unpadded <=4096 chars, no control characters",
            ));
        }
        name_chars = name_chars.saturating_add(name.chars().count());
        if name_chars > 1_000_000 {
            return Err(err("node names exceed 1000000 total chars"));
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
        if !ident_ok(&a)
            || !ident_ok(&b)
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
            if let Some(nbs) = adj.get(&cur) {
                for nb in nbs {
                    if !dist.contains_key(nb) {
                        let (pc, pn) = (node_pt(&cur)?, node_pt(nb)?);
                        let nd = dist[&cur] + (pc.0 - pn.0).hypot(pc.1 - pn.1);
                        dist.insert(nb.clone(), nd);
                        queue.push_back(nb.clone());
                    }
                }
            }
        }
        let dist_sum: f64 = dist.values().sum();
        let mut pv = path_weight * dist_sum;
        if !pv.is_finite() {
            // Scaled fallback: dist sum overflowed although
            // path_weight * dist_sum is finite (incl. path_weight 0).
            let scale = dist.values().cloned().fold(0.0f64, f64::max);
            if scale > 0.0 && scale.is_finite() {
                pv = path_weight * scale * dist.values().map(|d| d / scale).sum::<f64>();
            } else if path_weight == 0.0 {
                pv = 0.0;
            }
        }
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
        _ => return Err(OrganelleError::new("not_found", "unknown op")),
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
            // Wave111: terms summed in input order rounded genuine
            // tiny terms against a huge head term; sum ascending.
            let mut terms: Vec<f64> = w
                .iter()
                .zip(&m)
                .zip(&p)
                .map(|((wi, mi), pi)| wi * (mi + pi))
                .collect();
            terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
            let mut total: f64 = terms.iter().sum();
            if !total.is_finite() {
                // mi+pi overflowed although wi*(mi+pi) is finite.
                let mut terms: Vec<f64> = w
                    .iter()
                    .zip(&m)
                    .zip(&p)
                    .map(|((wi, mi), pi)| wi * mi + wi * pi)
                    .collect();
                terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
                total = terms.iter().sum();
            }
            if !total.is_finite() {
                return Err(err("cost not finite"));
            }
            Ok(serde_json::json!({"cost": nz(total)}))
        }
        "derivative" => {
            // Optionals first: mistyped dt/window_size not masked by
            // malformed values/alpha.
            let dt = num_or(input, "dt", 1.0)?;
            if dt <= 0.0 {
                return Err(err("dt must be > 0"));
            }
            let window = match input.get("window_size") {
                None => None,
                Some(v) => Some(
                    v.as_i64()
                        .filter(|w| *w >= 1)
                        .ok_or_else(|| err("window_size must be a positive integer"))?,
                ),
            };
            // Shape cap on borrowed input before converting values.
            let values_raw = input["values"]
                .as_array()
                .ok_or_else(|| err("number array required"))?;
            if values_raw.len() > 10_000 {
                return Err(err("values capped at 10000"));
            }
            let values = f64_list(&input["values"])?;
            let alpha = num(input, "alpha")?;
            if !(alpha > 0.0 && alpha <= 1.0) {
                return Err(err("alpha must be in (0, 1]."));
            }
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
                // Wave111: raw value differences overflowed although
                // the weighted derivative is finite; half-differences
                // (exact scaling) and ascending term order.
                let mut terms: Vec<f64> = Vec::new();
                for j in start..i {
                    let d1 = ((i - j) as f64).max(1e-12);
                    let d0 = ((i - j - 1) as f64).max(1e-12);
                    terms.push(
                        (d1.powf(-alpha) - d0.powf(-alpha))
                            * (values[j + 1] / 2.0 - values[j] / 2.0),
                    );
                }
                terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
                let accum: f64 = terms.iter().sum();
                let d = (accum / (gamma_val * dt.powf(alpha))) * 2.0;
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
        contracts: vec![
            Contract { op: "gamma".to_string(), description: "Lanczos Gamma(z)".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["z"],"properties":{"z":{"type":"number"}}}), mutation_class: None, required_capability: None },
            Contract { op: "weights".to_string(), description: "Normalized Caputo kernel weights".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["num_steps","alpha"],"properties":{"num_steps":{"type":"integer","minimum":0,"maximum":100000},"alpha":{"type":"number","minimum":0,"maximum":1}}}), mutation_class: None, required_capability: None },
            Contract { op: "contributions".to_string(), description: "Incremental material/path contributions".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","edge_sequence","root"],"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"edge_sequence":{"type":"array","maxItems":10000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","minLength":1,"maxLength":4096}}},"root":{"type":"string","minLength":1,"maxLength":4096},"path_weight":{"type":"number","minimum":0,"default":0.2}}}), mutation_class: None, required_capability: None },
            Contract { op: "cost".to_string(), description: "Fractional tree cost".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","edge_sequence","root"],"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"edge_sequence":{"type":"array","maxItems":10000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","minLength":1,"maxLength":4096}}},"root":{"type":"string","minLength":1,"maxLength":4096},"path_weight":{"type":"number","minimum":0,"default":0.2},"alpha":{"type":"number","minimum":0,"maximum":1,"default":0.5}}}), mutation_class: None, required_capability: None },
            Contract { op: "derivative".to_string(), description: "Discrete Caputo derivative".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values","alpha"],"properties":{"values":{"type":"array","maxItems":10000,"items":{"type":"number"}},"alpha":{"type":"number","minimum":0,"maximum":1},"dt":{"type":"number","minimum":0,"default":1},"window_size":{"type":"integer","minimum":1}}}), mutation_class: None, required_capability: None },
        ],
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
