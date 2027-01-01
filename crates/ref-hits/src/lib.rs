//! ref-hits (codon `hi`) — Kleinberg HITS hub/authority (1999):
//! a = A^T h, h = A a, L2-normalized each iteration, converge on L1 delta.
//! Acquired wave5 cap307 from unmapped
//! `algo:3a-hits-hub-authority-with-the-convergence-proof-kleinberg-1999`.
//! Exact deterministic power iteration; fail-closed on empty graph,
//! unknown endpoint (when `nodes` given), bad tol/iterations. Duplicate
//! edges deduplicated and counted, not hidden. Non-convergence is
//! reported (`converged:false`), never dressed as success.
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

/// Wave141: extended invisible set (variation selectors incl.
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
/// Wave141: name the actual JSON shape; missing vs null vs mistyped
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
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    // Wave109: control-only check let bidi/invisible lookalikes rank as
    // distinct nodes.
    if s.chars().count() > 4096 || s.chars().any(|c| c.is_control() || is_invisible(c)) {
        return Err(err(format!(
            "{what} exceeds 4096 chars or contains control characters"
        )));
    }
    Ok(())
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

fn padded(s: &str) -> bool {
    s.trim() != s
}

pub struct Graph {
    pub nodes: Vec<String>,
    pub edges: Vec<(usize, usize)>,
    pub dupes: usize,
}
pub fn parse_graph(input: &Value) -> Result<Graph, OrganelleError> {
    let raw_v = field(input, "edges")?;
    let raw = raw_v
        .as_array()
        .ok_or_else(|| err(format!("edges: expected array, got {}", shape(raw_v))))?;
    if raw.is_empty() {
        return Err(err("edges: non-empty required"));
    }
    if raw.len() > 100_000 {
        return Err(err("edges: exceeds 100000 entries"));
    }
    // Wave109: per-id cap but no total; ids were cloned into pair/node
    // sets before any budget decision (3000 x 2 x 4096 chars passed).
    {
        let mut total_chars = 0usize;
        if let Some(ns) = input.get("nodes").and_then(|v| v.as_array()) {
            for n in ns {
                if let Some(n) = n.as_str() {
                    total_chars = total_chars.saturating_add(n.chars().count());
                }
            }
        }
        for e in raw {
            let ends: [Option<&str>; 2] = if let Some(a) = e.as_array() {
                [
                    a.first().and_then(|v| v.as_str()),
                    a.get(1).and_then(|v| v.as_str()),
                ]
            } else if e.is_object() {
                [e["from"].as_str(), e["to"].as_str()]
            } else {
                [None, None]
            };
            for end in ends.into_iter().flatten() {
                total_chars = total_chars.saturating_add(end.chars().count());
            }
            if total_chars > 10_000_000 {
                return Err(err("node id total chars exceeds 10000000"));
            }
        }
        if total_chars > 10_000_000 {
            return Err(err("node id total chars exceeds 10000000"));
        }
    }
    let mut declared: Option<BTreeSet<String>> = None;
    if let Some(ns) = input.get("nodes") {
        let arr = ns
            .as_array()
            .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(ns))))?;
        if arr.len() > 100_000 {
            return Err(err("nodes: exceeds 100000 entries"));
        }
        let mut set = BTreeSet::new();
        for (ni, n) in arr.iter().enumerate() {
            let n = n
                .as_str()
                .ok_or_else(|| err(format!("nodes[{ni}]: expected string, got {}", shape(n))))?;
            if n.trim().is_empty() || padded(n) {
                return Err(err(format!("nodes[{ni}]: non-blank unpadded id required")));
            }
            cap_str(n, &format!("nodes[{ni}]"))?;
            if !set.insert(n.to_string()) {
                return Err(err(format!("nodes[{ni}]: duplicate node id")));
            }
        }
        if set.is_empty() {
            return Err(err("nodes: non-empty required"));
        }
        declared = Some(set);
    }
    let mut node_set: BTreeSet<String> = declared.clone().unwrap_or_default();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (ei, e) in raw.iter().enumerate() {
        let (f, t) = if let Some(a) = e.as_array() {
            if a.len() != 2 {
                return Err(err(format!("edges[{ei}]: [from,to] pair required")));
            }
            (Some(&a[0]), Some(&a[1]))
        } else if e.is_object() {
            check_fields(e, &["from", "to"])
                .map_err(|er| err(format!("edges[{ei}]: {}", er.message)))?;
            (e.get("from"), e.get("to"))
        } else {
            return Err(err(format!(
                "edges[{ei}]: expected [from,to] pair or {{from,to}} object, got {}",
                shape(e)
            )));
        };
        let f_v = f.ok_or_else(|| err(format!("edges[{ei}].from: missing required field")))?;
        let t_v = t.ok_or_else(|| err(format!("edges[{ei}].to: missing required field")))?;
        let f = f_v
            .as_str()
            .ok_or_else(|| {
                err(format!(
                    "edges[{ei}].from: expected string, got {}",
                    shape(f_v)
                ))
            })?
            .to_string();
        let t = t_v
            .as_str()
            .ok_or_else(|| {
                err(format!(
                    "edges[{ei}].to: expected string, got {}",
                    shape(t_v)
                ))
            })?
            .to_string();
        if f.trim().is_empty() || t.trim().is_empty() || padded(&f) || padded(&t) {
            return Err(err(format!(
                "edges[{ei}]: non-blank unpadded node id required"
            )));
        }
        cap_str(&f, &format!("edges[{ei}]"))?;
        cap_str(&t, &format!("edges[{ei}]"))?;
        if let Some(d) = &declared {
            if !d.contains(&f) || !d.contains(&t) {
                return Err(err(format!("edges[{ei}]: endpoint not in nodes")));
            }
        }
        node_set.insert(f.clone());
        node_set.insert(t.clone());
        pairs.push((f, t));
    }
    let nodes: Vec<String> = node_set.into_iter().collect();
    let idx: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let mut seen = BTreeSet::new();
    let mut edges = Vec::new();
    let mut dupes = 0;
    for (f, t) in pairs {
        let e = (idx[f.as_str()], idx[t.as_str()]);
        if seen.insert(e) {
            edges.push(e);
        } else {
            dupes += 1;
        }
    }
    Ok(Graph {
        nodes,
        edges,
        dupes,
    })
}
fn normalize(v: &mut [f64]) -> Result<(), OrganelleError> {
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if n == 0.0 || !n.is_finite() {
        return Err(err(
            "degenerate graph: zero norm (no edges into/out of support)",
        ));
    }
    for x in v.iter_mut() {
        *x /= n;
    }
    Ok(())
}
/// One HITS sweep: authority from hub, then hub from new authority.
pub fn step(g: &Graph, hub: &[f64]) -> Result<(Vec<f64>, Vec<f64>), OrganelleError> {
    // Wave109: direct Graph construction bypassed parse_graph caps/dedup:
    // duplicate edges counted twice, duplicate/oversized node sets passed.
    if g.nodes.len() > 100_000 || g.edges.len() > 100_000 {
        return Err(err("graph exceeds 100000 nodes/edges"));
    }
    {
        let mut seen = std::collections::HashSet::new();
        for n in &g.nodes {
            if n.trim().is_empty() || padded(n) {
                return Err(err("nodes[]: non-blank unpadded id required"));
            }
            cap_str(n, "nodes[]")?;
            if !seen.insert(n.as_str()) {
                return Err(err("nodes[]: duplicate node id"));
            }
        }
        let mut edges = g.edges.clone();
        edges.sort_unstable();
        if edges.windows(2).any(|w| w[0] == w[1]) {
            return Err(err("edges[]: duplicate edge"));
        }
    }
    if hub.len() != g.nodes.len() {
        return Err(err("hub: length must match nodes"));
    }
    if hub.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Err(err("hub[]: finite >=0 required"));
    }
    if g.edges
        .iter()
        .any(|&(f, t)| f >= g.nodes.len() || t >= g.nodes.len())
    {
        return Err(err("edges[]: index out of bounds"));
    }
    // scale hub by max weight: unscaled 1e308 weights sum to inf
    let mx = hub.iter().cloned().fold(0.0f64, f64::max);
    let scaled: Vec<f64> = if mx > 0.0 {
        hub.iter().map(|w| w / mx).collect()
    } else {
        hub.to_vec()
    };
    let mut a = vec![0.0; g.nodes.len()];
    for &(f, t) in &g.edges {
        a[t] += scaled[f];
    }
    normalize(&mut a)?;
    let mut h = vec![0.0; g.nodes.len()];
    for &(f, t) in &g.edges {
        h[f] += a[t];
    }
    normalize(&mut h)?;
    Ok((a, h))
}
pub fn rank(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "tol", "max_iter"])?;
    // optionals validated before the graph
    let tol = match input.get("tol") {
        None => 1e-12,
        Some(v) => exact(v).ok_or_else(|| {
            err(format!(
                "tol: expected number (integers within 2^53), got {}",
                shape(v)
            ))
        })?,
    };
    if !(tol > 0.0 && tol < 1.0) {
        return Err(err("tol: (0,1) required"));
    }
    let max_iter = match input.get("max_iter") {
        None => 1000,
        Some(v) => v.as_u64().ok_or_else(|| {
            err(format!(
                "max_iter: expected non-negative integer, got {}",
                shape(v)
            ))
        })?,
    };
    if max_iter == 0 || max_iter > 1_000_000 {
        return Err(err("max_iter: 1..=1000000 required"));
    }
    let g = parse_graph(input)?;
    // per-iteration work is O(edges + nodes), not O(edges) alone
    if max_iter as u128 * (g.edges.len() + g.nodes.len()) as u128 > 10_000_000 {
        return Err(err("work cap: max_iter * (edges + nodes) exceeds 10000000"));
    }
    let n = g.nodes.len();
    let mut hub = vec![1.0 / (n as f64).sqrt(); n];
    let mut auth = hub.clone();
    let (mut iters, mut delta, mut converged) = (0u64, f64::INFINITY, false);
    for i in 1..=max_iter {
        let (a, h) = step(&g, &hub)?;
        delta = a.iter().zip(&auth).map(|(x, y)| (x - y).abs()).sum::<f64>()
            + h.iter().zip(&hub).map(|(x, y)| (x - y).abs()).sum::<f64>();
        auth = a;
        hub = h;
        iters = i;
        if delta < tol {
            converged = true;
            break;
        }
    }
    let mut rows: Vec<Value> = (0..n)
        .map(|i| {
            serde_json::json!(
        {"node": g.nodes[i], "authority": auth[i], "hub": hub[i]})
        })
        .collect();
    rows.sort_by(|x, y| {
        y["authority"]
            .as_f64()
            .unwrap()
            .partial_cmp(&x["authority"].as_f64().unwrap())
            .unwrap()
            .then(x["node"].as_str().cmp(&y["node"].as_str()))
    });
    Ok(
        serde_json::json!({"nodes": rows, "node_count": n, "edge_count": g.edges.len(),
        "duplicate_edges_dropped": g.dupes, "iterations": iters, "converged": converged,
        "final_delta": delta, "tol": tol}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "rank" => rank(input),
        "step" => {
            check_fields(input, &["edges", "nodes", "hub"])?;
            // hub shape/weights validated before the graph
            let hub_v = field(input, "hub")?;
            let hub_map = hub_v.as_object().ok_or_else(|| {
                err(format!(
                    "hub: expected object node->weight, got {}",
                    shape(hub_v)
                ))
            })?;
            if hub_map.len() > 100_000 {
                return Err(err("hub: exceeds 100000 entries"));
            }
            for (k, v) in hub_map {
                let w = exact(v).ok_or_else(|| {
                    err(format!(
                        "hub.{}: expected numeric (integers within 2^53), got {}",
                        echo(k),
                        shape(v)
                    ))
                })?;
                if !w.is_finite() || w < 0.0 {
                    return Err(err(format!("hub.{}: finite >=0 required", echo(k))));
                }
            }
            let g = parse_graph(input)?;
            let idx: BTreeMap<&str, usize> = g
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), i))
                .collect();
            let mut hub = vec![0.0; g.nodes.len()];
            for (k, v) in hub_map {
                let i = *idx
                    .get(k.as_str())
                    .ok_or_else(|| err(format!("hub: unknown node {}", echo(k))))?;
                hub[i] = exact(v).unwrap();
            }
            let (a, h) = step(&g, &hub)?;
            let to_map = |v: &[f64]| -> Value {
                g.nodes
                    .iter()
                    .zip(v)
                    .map(|(n, x)| (n.clone(), serde_json::json!(x)))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            };
            Ok(serde_json::json!({"authority": to_map(&a), "hub": to_map(&h)}))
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
        name: "hits".to_string(),
        codon: "hi".to_string(),
        version: "1.0.0".to_string(),
        description: "Kleinberg HITS hub/authority power iteration".to_string(),
        contracts: vec![
            Contract {
                op: "rank".to_string(),
                description: "Converged hub/authority scores for a directed graph".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges"],"properties":{"edges":{"description":"[from,to] pairs or {from,to} objects; canonical node ids; duplicate edges deduplicated and counted; 10000000 total node id text","type":"array","minItems":1,"maxItems":100000,"items":{"description":"[from,to] pair or {from,to} object with canonical node ids"}},"nodes":{"description":"canonical node ids, unique","type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"tol":{"description":"tol in (0,1) exclusive; integers within 2^53","type":"number","minimum":0,"maximum":1,"default":1e-12},"max_iter":{"description":"work cap max_iter*(edges+nodes) at most 10000000","type":"integer","minimum":1,"maximum":1000000,"default":1000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One HITS sweep from given hub weights".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges","hub"],"properties":{"edges":{"description":"[from,to] pairs or {from,to} objects; canonical node ids; duplicate edges deduplicated and counted; 10000000 total node id text","type":"array","minItems":1,"maxItems":100000,"items":{"description":"[from,to] pair or {from,to} object with canonical node ids"}},"nodes":{"description":"canonical node ids, unique","type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"hub":{"description":"hub keys must be graph nodes; finite weights >=0, integers within 2^53","type":"object","additionalProperties":{"type":"number","minimum":0}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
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
    fn inp(edges: Vec<(&str, &str)>) -> Value {
        serde_json::json!({"edges": edges.iter().map(|(f,t)| serde_json::json!([f,t])).collect::<Vec<_>>()})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn star_authority_wins() {
        // a,b,c -> d ; d is sole authority, a=b=c hubs
        let o = rank(&inp(vec![("a", "d"), ("b", "d"), ("c", "d")])).unwrap();
        assert_eq!(o["converged"], true);
        assert_eq!(o["nodes"][0]["node"], "d");
        assert!((o["nodes"][0]["authority"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        let hub_a = o["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["node"] == "a")
            .unwrap()["hub"]
            .as_f64()
            .unwrap();
        assert!((hub_a - 1.0 / 3f64.sqrt()).abs() < 1e-9);
    }
    #[test]
    fn mutual_pair_equal() {
        let o = rank(&inp(vec![("a", "b"), ("b", "a")])).unwrap();
        for r in o["nodes"].as_array().unwrap() {
            assert!((r["authority"].as_f64().unwrap() - 1.0 / 2f64.sqrt()).abs() < 1e-9);
        }
    }
    #[test]
    fn chain_end_authority() {
        // a->b->c: A^T A=diag(0,1,1), auth b=c=1/sqrt2, a=0 (degenerate, honest)
        let o = rank(&inp(vec![("a", "b"), ("b", "c")])).unwrap();
        assert_eq!(o["converged"], true);
        let get = |n: &str| {
            o["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["node"] == n)
                .unwrap()["authority"]
                .as_f64()
                .unwrap()
        };
        assert!(get("a").abs() < 1e-9);
        assert!((get("b") - 1.0 / 2f64.sqrt()).abs() < 1e-9);
        assert!((get("c") - 1.0 / 2f64.sqrt()).abs() < 1e-9);
    }
    #[test]
    fn dupes_counted_and_nodes_enforced() {
        let mut v = inp(vec![("a", "b"), ("a", "b")]);
        v["nodes"] = serde_json::json!(["a", "b", "z"]);
        let o = rank(&v).unwrap();
        assert_eq!(o["duplicate_edges_dropped"], 1);
        assert_eq!(o["node_count"], 3);
        let mut bad = inp(vec![("a", "q")]);
        bad["nodes"] = serde_json::json!(["a", "b"]);
        assert!(rank(&bad).is_err());
    }
    #[test]
    fn step_exact() {
        let o = handle_op(
            "step",
            &serde_json::json!(
        {"edges":[["a","d"],["b","d"]],"hub":{"a":1.0,"b":1.0}}),
        )
        .unwrap();
        assert!((o["authority"]["d"].as_f64().unwrap() - 1.0).abs() < 1e-12);
        assert!((o["hub"]["a"].as_f64().unwrap() - 1.0 / 2f64.sqrt()).abs() < 1e-12);
    }
    #[test]
    fn fail_closed() {
        assert!(rank(&serde_json::json!({"edges":[]})).is_err());
        assert!(rank(&serde_json::json!({})).is_err());
        let mut v = inp(vec![("a", "b")]);
        v["tol"] = serde_json::json!(0.0);
        assert!(rank(&v).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
