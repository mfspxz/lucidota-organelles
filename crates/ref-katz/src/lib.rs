//! ref-katz (codon `kz`) — Katz centrality, full infinite series
//! (cap318, wave8): x = alpha * A^T x + beta * 1, i.e.
//! x = beta * sum_{l>=0} alpha^l (A^T)^l 1 — every walk counted,
//! attenuated by alpha^length. Distinct from the mapped truncated
//! Katz-3 (a26, linkpred): no truncation here. Solved by fixed-point
//! iteration to residual < 1e-12; admission is fail-closed on a
//! sufficient convergence bound: alpha * sigma_max(A) < 1 with
//! sigma_max from power iteration on A^T A (PSD, always converges),
//! so a rejected alpha may still converge mathematically — the
//! rejection says exactly that. `spectral_radius` reports rho(A) by
//! power iteration with an honest converged flag (periodic spectra
//! may not converge; never faked). Acquired from unmapped
//! `algo:no-trace-full-infinite-series-katz`. Fail-closed:
//! alpha<=0, beta<=0, non-positive weights, self-edges, empty ids.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let o = input
        .as_object()
        .ok_or_else(|| err("input object required"))?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn node(v: &Value, what: &str) -> Result<String, OrganelleError> {
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: string required")))?;
    if s.is_empty()
        || s.trim() != s
        || s.chars().count() > 4096
        || s.chars().any(|c| c.is_control())
    {
        return Err(err(format!(
            "{what}: non-blank, unpadded, <=4096 chars, no control characters required"
        )));
    }
    Ok(s.to_string())
}
struct Graph {
    nodes: Vec<String>,
    edges: Vec<(usize, usize, f64)>,
}
fn parse_graph(input: &Value) -> Result<Graph, OrganelleError> {
    let edges = input["edges"]
        .as_array()
        .ok_or_else(|| err("edges: array required"))?;
    if edges.is_empty() || edges.len() > 100_000 {
        return Err(err("edges: 1..=100000 required"));
    }
    let mut set: BTreeSet<String> = BTreeSet::new();
    if let Some(ns) = input.get("nodes") {
        let ns = ns.as_array().ok_or_else(|| err("nodes: array required"))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: <=100000 required"));
        }
        for n in ns {
            if !set.insert(node(n, "nodes[]")?) {
                return Err(err("nodes[]: duplicates not allowed"));
            }
        }
    }
    let mut wmap: BTreeMap<(String, String), f64> = BTreeMap::new();
    for e in edges {
        check_fields(e, &["from", "to", "weight"])?;
        let f = node(&e["from"], "edges[].from")?;
        let t = node(&e["to"], "edges[].to")?;
        if f == t {
            return Err(err("edges[]: from != to required"));
        }
        let w = match e.get("weight") {
            Some(v) => {
                let w = exact(v)
                    .ok_or_else(|| err("edges[].weight: numeric (integers <=2^53) required"))?;
                if !w.is_finite() || w <= 0.0 {
                    return Err(err("edges[].weight: >0 finite required"));
                }
                w
            }
            None => 1.0,
        };
        set.insert(f.clone());
        set.insert(t.clone());
        let summed = wmap.entry((f, t)).or_insert(0.0);
        *summed += w;
        if !summed.is_finite() {
            return Err(err("edges[]: summed weight overflow"));
        }
    }
    if set.len() > 100_000 {
        return Err(err("nodes: <=100000 required"));
    }
    let nodes: Vec<String> = set.into_iter().collect();
    let idx: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let edges = wmap
        .iter()
        .map(|((f, t), w)| (idx[f], idx[t], *w))
        .collect();
    Ok(Graph { nodes, edges })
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
fn validate_nodes_shape(input: &Value) -> Result<(), OrganelleError> {
    if let Some(ns) = input.get("nodes") {
        let ns = ns.as_array().ok_or_else(|| err("nodes: array required"))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: <=100000 required"));
        }
        for n in ns {
            node(n, "nodes[]")?;
        }
    }
    Ok(())
}
fn positive(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    let x = match input.get(key) {
        Some(v) => {
            exact(v).ok_or_else(|| err(format!("{key}: numeric (integers <=2^53) required")))?
        }
        None => default,
    };
    if !x.is_finite() || x <= 0.0 {
        return Err(err(format!("{key}: >0 finite required")));
    }
    Ok(x)
}
fn apply_at(g: &Graph, x: &[f64]) -> Vec<f64> {
    // (A^T x)_to += w * x_from
    let mut y = vec![0.0; g.nodes.len()];
    for &(f, t, w) in &g.edges {
        y[t] += w * x[f];
    }
    y
}
fn apply_a(g: &Graph, x: &[f64]) -> Vec<f64> {
    // (A x)_from += w * x_to
    let mut y = vec![0.0; g.nodes.len()];
    for &(f, t, w) in &g.edges {
        y[f] += w * x[t];
    }
    y
}
fn norm(x: &[f64]) -> f64 {
    let m = x.iter().map(|v| v.abs()).fold(0.0, f64::max);
    if m == 0.0 || !m.is_finite() {
        return m;
    }
    m * x.iter().map(|v| (v / m) * (v / m)).sum::<f64>().sqrt()
}
/// sigma_max via power iteration on A^T A. Returns (sigma, iters, converged).
fn sigma_max(g: &Graph) -> (f64, usize, bool) {
    let n = g.nodes.len();
    let mut x = vec![1.0 / (n as f64).sqrt(); n];
    let (mut sigma, mut converged) = (0.0, false);
    for i in 1..=10000 {
        // Staged scaling: sigma = sqrt(||A x|| * ||A^T (A x/||A x||)||),
        // so neither A^T A nor lambda_max = sigma^2 need overflow.
        let y1 = apply_a(g, &x);
        let s1 = norm(&y1);
        if s1 == 0.0 {
            return (0.0, i, true);
        }
        let u: Vec<f64> = y1.iter().map(|v| v / s1).collect();
        let y2 = apply_at(g, &u);
        let s2 = norm(&y2);
        if s2 == 0.0 {
            return (0.0, i, true);
        }
        let new_sigma = s1.sqrt() * s2.sqrt();
        x = y2.iter().map(|v| v / s2).collect();
        if (new_sigma - sigma).abs() < 1e-13 * new_sigma.max(1.0) {
            sigma = new_sigma;
            converged = true;
            return (sigma, i, converged);
        }
        sigma = new_sigma;
    }
    (sigma, 10000, converged)
}
pub fn centrality(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "alpha", "beta"])?;
    let alpha = positive(input, "alpha", 0.1)?;
    let beta = positive(input, "beta", 1.0)?;
    validate_nodes_shape(input)?;
    let g = parse_graph(input)?;
    let (sigma, _, _) = sigma_max(&g);
    if !sigma.is_finite() {
        return Err(err("sigma_max non-finite"));
    }
    if alpha * sigma >= 1.0 {
        return Err(err(format!(
            "alpha={alpha} rejected: alpha*sigma_max(A)={:.6} >= 1 (sufficient bound; \
             series may still converge for alpha < 1/rho(A), rho <= sigma_max={sigma:.6})",
            alpha * sigma
        )));
    }
    let n = g.nodes.len();
    let mut x = vec![beta; n];
    let (mut iter, mut residual, mut rel_residual) = (0usize, f64::INFINITY, f64::INFINITY);
    while iter < 100000 {
        iter += 1;
        let atx = apply_at(&g, &x);
        let next: Vec<f64> = atx.iter().map(|v| alpha * v + beta).collect();
        residual = next
            .iter()
            .zip(&x)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        let scale = next.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        rel_residual = if scale > 0.0 {
            residual / scale
        } else {
            residual
        };
        x = next;
        if rel_residual < 1e-13 {
            break;
        }
    }
    if x.iter().any(|v| !v.is_finite()) || !residual.is_finite() {
        return Err(err("centrality result non-finite"));
    }
    let mut rows: Vec<Value> = g
        .nodes
        .iter()
        .zip(&x)
        .map(|(n, v)| serde_json::json!({"node": n, "katz": v}))
        .collect();
    rows.sort_by(|a, b| {
        b["katz"]
            .as_f64()
            .unwrap()
            .total_cmp(&a["katz"].as_f64().unwrap())
            .then_with(|| a["node"].as_str().cmp(&b["node"].as_str()))
    });
    Ok(
        serde_json::json!({"alpha": alpha, "beta": beta, "sigma_max": sigma,
        "alpha_sigma": alpha * sigma, "iterations": iter, "residual": residual,
        "converged": rel_residual < 1e-12, "centrality": rows,
        "note": "full infinite series x=beta*sum alpha^l (A^T)^l 1, not truncated Katz-3"}),
    )
}
pub fn spectral_radius(input: &Value) -> Result<Value, OrganelleError> {
    // alpha/beta accepted (existing callers pass the centrality input
    // shape) but validated, never silently ignored when mistyped.
    check_fields(input, &["edges", "nodes", "alpha", "beta"])?;
    let _ = positive(input, "alpha", 0.1)?;
    let _ = positive(input, "beta", 1.0)?;
    validate_nodes_shape(input)?;
    let g = parse_graph(input)?;
    let n = g.nodes.len();
    let mut x = vec![1.0 / (n as f64).sqrt(); n];
    let (mut rho, mut converged, mut iter) = (0.0, false, 0usize);
    for i in 1..=10000 {
        iter = i;
        let y = apply_a(&g, &x);
        let ny = norm(&y);
        if ny == 0.0 {
            rho = 0.0;
            converged = true;
            break;
        }
        x = y.iter().map(|v| v / ny).collect();
        if (ny - rho).abs() < 1e-13 * ny.max(1.0) {
            rho = ny;
            converged = true;
            break;
        }
        rho = ny;
    }
    let (sigma, _, _) = sigma_max(&g);
    if !rho.is_finite() || !sigma.is_finite() {
        return Err(err("spectral result non-finite"));
    }
    Ok(
        serde_json::json!({"spectral_radius": rho, "converged": converged,
        "iterations": iter, "sigma_max": sigma,
        "alpha_max_sufficient": if sigma > 0.0 { serde_json::json!(1.0 / sigma) } else { Value::Null },
        "note": "rho by power iteration; converged=false means periodic/complex dominant spectrum, value is an estimate, sigma_max bound still valid"}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "centrality" => centrality(input),
        "spectral_radius" => spectral_radius(input),
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "katz".to_string(), codon: "kz".to_string(),
        version: "1.0.0".to_string(), description: "Katz centrality full infinite series (fail-closed alpha*sigma_max bound) + spectral radius estimate".to_string(),
        contracts: vec![Contract { op: "centrality".to_string(), description: "Katz x = alpha A^T x + beta, all walks attenuated, residual reported".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges"],"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000},"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"alpha":{"type":"number","minimum":0},"beta":{"type":"number","minimum":0}}}), mutation_class: None, required_capability: None },
            Contract { op: "spectral_radius".to_string(), description: "rho(A) by power iteration with converged flag, plus sigma_max sufficient alpha bound".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges"],"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000},"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"alpha":{"type":"number","minimum":0},"beta":{"type":"number","minimum":0}}}), mutation_class: None, required_capability: None }],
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
    fn dag() -> Value {
        serde_json::json!({"edges":[
        {"from":"a","to":"b"},{"from":"a","to":"c"},{"from":"b","to":"c"}],
        "alpha":0.5,"beta":1.0})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn dag_exact_walks() {
        // x_a=1; x_b=1+0.5*1=1.5; x_c=1+0.5*(x_a+x_b)=2.25 (walks a->c, b->c, a->b->c attenuated)
        let o = centrality(&dag()).unwrap();
        let get = |n: &str| {
            o["centrality"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["node"] == n)
                .unwrap()["katz"]
                .as_f64()
                .unwrap()
        };
        assert!((get("a") - 1.0).abs() < 1e-9);
        assert!((get("b") - 1.5).abs() < 1e-9);
        assert!((get("c") - 2.25).abs() < 1e-9);
        assert_eq!(o["converged"], true);
    }
    #[test]
    fn beta_scales_linearly() {
        let mut inp = dag();
        inp["beta"] = serde_json::json!(2.0);
        let o = centrality(&inp).unwrap();
        assert!((o["centrality"][0]["katz"].as_f64().unwrap() - 4.5).abs() < 1e-9);
    }
    #[test]
    fn cycle_spectral_radius_one() {
        let o = spectral_radius(&serde_json::json!({"edges":[
            {"from":"a","to":"b"},{"from":"b","to":"c"},{"from":"c","to":"a"}]}))
        .unwrap();
        assert!((o["spectral_radius"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    }
    #[test]
    fn dag_spectral_radius_zero() {
        let o = spectral_radius(&dag()).unwrap();
        assert!(o["spectral_radius"].as_f64().unwrap() < 1e-9);
        assert_eq!(o["converged"], true);
    }
    #[test]
    fn alpha_bound_fail_closed() {
        // 2-cycle sigma_max=1: alpha=1 rejected, alpha=0.5 admitted
        let cyc = |a: f64| {
            serde_json::json!({"edges":[
            {"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":a})
        };
        assert!(centrality(&cyc(1.0)).is_err());
        let o = centrality(&cyc(0.5)).unwrap();
        // x = 0.5 x + 1 => x=2 both
        assert!((o["centrality"][0]["katz"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    }
    #[test]
    fn fail_closed() {
        assert!(centrality(&serde_json::json!({"edges":[]})).is_err());
        assert!(centrality(&serde_json::json!({"edges":[{"from":"a","to":"a"}]})).is_err());
        let mut inp = dag();
        inp["alpha"] = serde_json::json!(0.0);
        assert!(centrality(&inp).is_err());
        let mut inp = dag();
        inp["beta"] = serde_json::json!(-1.0);
        assert!(centrality(&inp).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
