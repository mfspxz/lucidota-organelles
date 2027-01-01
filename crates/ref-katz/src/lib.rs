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

/// Wave140: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave140: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_at(input, allowed, "input")
}
fn check_fields_at(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let o = input.as_object().ok_or_else(|| {
        err(format!(
            "{what}: expected object input, got {}",
            shape(input)
        ))
    })?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("{what}: unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn node_str<'a>(v: &'a Value, what: &str) -> Result<&'a str, OrganelleError> {
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: expected string, got {}", shape(v))))?;
    // Canonical identity (Wave108): bidi/invisible lookalikes were
    // distinct node identities.
    if s.is_empty()
        || s.trim() != s
        || s.chars().count() > 4096
        || s.chars().any(|c| c.is_control() || is_invisible(c))
    {
        return Err(err(format!(
            "{what}: non-blank, unpadded, <=4096 chars, no control/invisible/bidi characters required"
        )));
    }
    Ok(s)
}
fn node(v: &Value, what: &str) -> Result<String, OrganelleError> {
    Ok(node_str(v, what)?.to_string())
}
struct Graph {
    nodes: Vec<String>,
    /// Weights scaled by wmax (Wave108: A x overflowed for w ~ 1e308
    /// although sigma_max/rho are finite); sigma/rho rescale by wmax.
    edges: Vec<(usize, usize, f64)>,
    wmax: f64,
}
fn parse_graph(input: &Value) -> Result<Graph, OrganelleError> {
    let edges = field(input, "edges")?.as_array().ok_or_else(|| {
        err(format!(
            "edges: expected array, got {}",
            shape(&input["edges"])
        ))
    })?;
    if edges.is_empty() || edges.len() > 100_000 {
        return Err(err("edges: 1..=100000 required"));
    }
    // Total node-text budget on borrowed strings (Wave108): per-name
    // 4096 cap with 100k edges cloned ~800MB into map keys.
    let mut total_text = 0usize;
    let mut budget = |s: &str| -> Result<(), OrganelleError> {
        total_text = total_text.saturating_add(s.len());
        if total_text > 10_000_000 {
            return Err(err("node text exceeds 10000000 total bytes"));
        }
        Ok(())
    };
    let mut set: BTreeSet<String> = BTreeSet::new();
    if let Some(ns) = input.get("nodes") {
        let ns = ns
            .as_array()
            .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(ns))))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: <=100000 required"));
        }
        for (ni, n) in ns.iter().enumerate() {
            budget(node_str(n, &format!("nodes[{ni}]"))?)?;
            if !set.insert(node(n, &format!("nodes[{ni}]"))?) {
                return Err(err(format!("nodes[{ni}]: duplicates not allowed")));
            }
        }
    }
    let mut wmap: BTreeMap<(String, String), f64> = BTreeMap::new();
    for (ei, e) in edges.iter().enumerate() {
        check_fields_at(e, &["from", "to", "weight"], &format!("edges[{ei}]"))?;
        let from_v = field(e, "from")
            .map_err(|_| err(format!("edges[{ei}].from: missing required field")))?;
        let to_v =
            field(e, "to").map_err(|_| err(format!("edges[{ei}].to: missing required field")))?;
        budget(node_str(from_v, &format!("edges[{ei}].from"))?)?;
        budget(node_str(to_v, &format!("edges[{ei}].to"))?)?;
        let f = node(from_v, &format!("edges[{ei}].from"))?;
        let t = node(to_v, &format!("edges[{ei}].to"))?;
        if f == t {
            return Err(err(format!("edges[{ei}]: from != to required")));
        }
        let w = match e.get("weight") {
            Some(v) => {
                let w = exact(v).ok_or_else(|| {
                    err(format!(
                        "edges[{ei}].weight: expected numeric (integers <=2^53), got {}",
                        shape(v)
                    ))
                })?;
                if !w.is_finite() || w <= 0.0 {
                    return Err(err(format!("edges[{ei}].weight: >0 finite required")));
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
            return Err(err(format!("edges[{ei}]: summed weight overflow")));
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
    let wmax = wmap.values().cloned().fold(0.0f64, f64::max);
    let edges = wmap
        .iter()
        .map(|((f, t), w)| (idx[f], idx[t], *w / wmax))
        .collect();
    Ok(Graph { nodes, edges, wmax })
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
        let ns = ns
            .as_array()
            .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(ns))))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: <=100000 required"));
        }
        for (ni, n) in ns.iter().enumerate() {
            node(n, &format!("nodes[{ni}]"))?;
        }
    }
    Ok(())
}
fn positive(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    let x = match input.get(key) {
        Some(v) => exact(v).ok_or_else(|| {
            err(format!(
                "{key}: expected numeric (integers <=2^53), got {}",
                shape(v)
            ))
        })?,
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
    let (sigma_scaled, _, _) = sigma_max(&g);
    let sigma = (g.wmax * sigma_scaled).min(f64::MAX);
    // Admission in scaled space: alpha*sigma itself can overflow/underflow.
    let alpha_w = alpha * g.wmax;
    let alpha_sigma = alpha_w * sigma_scaled;
    if !alpha_sigma.is_finite() || alpha_sigma >= 1.0 {
        return Err(err(format!(
            "alpha={alpha} rejected: alpha*sigma_max(A)={alpha_sigma:.6} >= 1 (sufficient bound; \
             series may still converge for alpha < 1/rho(A), rho <= sigma_max={sigma:.6})"
        )));
    }
    let n = g.nodes.len();
    // Solve z = alpha A^T z + 1, x = beta z (Wave108: A^T x overflowed
    // for beta ~ 1e308 although alpha makes the increment moderate).
    let mut z = vec![1.0; n];
    let (mut iter, mut residual, mut rel_residual) = (0usize, f64::INFINITY, f64::INFINITY);
    while iter < 100000 {
        iter += 1;
        let atz = apply_at(&g, &z);
        let next: Vec<f64> = atz.iter().map(|v| alpha_w * v + 1.0).collect();
        residual = next
            .iter()
            .zip(&z)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        let scale = next.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        rel_residual = if scale > 0.0 {
            residual / scale
        } else {
            residual
        };
        z = next;
        if rel_residual < 1e-13 {
            break;
        }
    }
    let x: Vec<f64> = z.iter().map(|v| beta * v).collect();
    let residual = (residual * beta).min(f64::MAX);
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
        "alpha_sigma": alpha_sigma, "iterations": iter, "residual": residual,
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
    let (sigma_scaled, _, _) = sigma_max(&g);
    let rho = rho * g.wmax;
    let sigma = sigma_scaled * g.wmax;
    if !rho.is_finite() || !sigma.is_finite() {
        return Err(err("spectral result non-finite"));
    }
    // 1/sigma overflowed to inf (serialized null) for tiny sigma; cap at
    // f64::MAX, still a sufficient bound there (Wave108).
    let alpha_max = if sigma_scaled > 0.0 {
        let v = (1.0 / sigma_scaled) / g.wmax;
        serde_json::json!(if v.is_finite() { v } else { f64::MAX })
    } else {
        Value::Null
    };
    Ok(
        serde_json::json!({"spectral_radius": rho, "converged": converged,
        "iterations": iter, "sigma_max": sigma,
        "alpha_max_sufficient": alpha_max,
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
        contracts: vec![Contract { op: "centrality".to_string(), description: "Katz x = alpha A^T x + beta, all walks attenuated, residual reported".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges"],"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["from","to"],"properties":{"from":{"description":"canonical node id, no control/invisible; total node text <= 10000000 bytes","type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096},"weight":{"description":"finite > 0","type":"number","minimum":0,"default":1.0}}}},"nodes":{"description":"unique canonical node ids","type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"alpha":{"description":"finite > 0","type":"number","minimum":0,"default":0.1},"beta":{"description":"finite > 0","type":"number","minimum":0,"default":1.0}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "spectral_radius".to_string(), description: "rho(A) by power iteration with converged flag, plus sigma_max sufficient alpha bound".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges"],"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["from","to"],"properties":{"from":{"description":"canonical node id, no control/invisible; total node text <= 10000000 bytes","type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096},"weight":{"description":"finite > 0","type":"number","minimum":0,"default":1.0}}}},"nodes":{"description":"unique canonical node ids","type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"alpha":{"description":"finite > 0","type":"number","minimum":0,"default":0.1},"beta":{"description":"finite > 0","type":"number","minimum":0,"default":1.0}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
