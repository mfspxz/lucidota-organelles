//! ref-label-propagation (codon `lb`) — label propagation community
//! detection (cap317, wave8): Raghavan–Albert–Kumara LPA made
//! deterministic — synchronous rounds, weighted neighbour-label vote,
//! ties break to the smallest label, initial label = own id. The
//! classic async form is order-dependent (random tie-breaks); this
//! organelle trades that for reproducibility and says so in output.
//! Synchronous LPA can oscillate on bipartite structure: visited
//! states are tracked and oscillation is reported, never hidden.
//! `score` computes exact weighted modularity Q of a partition.
//! Acquired from unmapped `algo:no-trace-label-propagation`.
//! Fail-closed: self-edges, non-positive/non-finite weights, empty
//! ids, partition not covering each node exactly once.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave138: extended invisible set (variation selectors incl.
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
/// Wave138: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave138: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave106: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn ident(s: &str) -> bool {
    // Wave106: invisible/bidi lookalikes were distinct nodes.
    canonical(s)
}
fn exact_f64(x: &Value) -> Option<f64> {
    // Integers beyond 2^53 in magnitude round through as_f64; reject
    // rather than silently change the caller's value. Compare the
    // integer magnitude before conversion (wave72 lesson).
    if let Some(u) = x.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(i) = x.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    x.as_f64().filter(|f| f.is_finite())
}

fn node(v: &Value, what: &str) -> Result<String, OrganelleError> {
    // Wave138: missing handled by callers; null/mistyped named here.
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: expected string, got {}", shape(v))))?;
    if !ident(s) {
        return Err(err(format!(
            "{what}: canonical identity (non-blank unpadded, no invisible/bidi) required"
        )));
    }
    Ok(s.to_string())
}
struct Graph {
    nodes: Vec<String>,
    idx: BTreeMap<String, usize>,
    adj: Vec<Vec<(usize, f64)>>,
    edges: Vec<(usize, usize, f64)>,
}
fn parse_graph(input: &Value) -> Result<Graph, OrganelleError> {
    let edges_v = field(input, "edges")?;
    let edges = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges: expected array, got {}", shape(edges_v))))?;
    if edges.is_empty() {
        return Err(err("edges: non-empty required"));
    }
    if edges.len() > 100_000 {
        return Err(err("edges: exceeds 100000"));
    }
    // Wave106: total identity-text budget on borrowed strings before
    // cloning nodes/edges into the set and weight map.
    let mut budget = 10_000_000usize;
    if let Some(ns) = input.get("nodes").and_then(|v| v.as_array()) {
        for n in ns {
            if let Some(s) = n.as_str() {
                budget = budget
                    .checked_sub(s.len())
                    .ok_or_else(|| err("graph: total identity text budget exceeded"))?;
            }
        }
    }
    for e in edges {
        for key in ["a", "b"] {
            if let Some(s) = e[key].as_str() {
                budget = budget
                    .checked_sub(s.len())
                    .ok_or_else(|| err("graph: total identity text budget exceeded"))?;
            }
        }
    }
    let _ = budget;
    let mut set: BTreeSet<String> = BTreeSet::new();
    if let Some(ns) = input.get("nodes") {
        let ns = ns
            .as_array()
            .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(ns))))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: exceeds 100000"));
        }
        for (i, n) in ns.iter().enumerate() {
            if !set.insert(node(n, &format!("nodes[{i}]"))?) {
                return Err(err(format!("nodes[{i}]: duplicate node")));
            }
        }
    }
    // undirected: canonical (min,max) key, parallel edges sum weights
    let mut wmap: BTreeMap<(String, String), f64> = BTreeMap::new();
    for (ei, e) in edges.iter().enumerate() {
        if !e.is_object() {
            return Err(err(format!(
                "edges[{ei}]: expected object, got {}",
                shape(e)
            )));
        }
        check_fields(e, &["a", "b", "weight"])
            .map_err(|_| err(format!("edges[{ei}]: unknown field")))?;
        let a_v = e
            .get("a")
            .ok_or_else(|| err(format!("edges[{ei}].a: missing required field")))?;
        let b_v = e
            .get("b")
            .ok_or_else(|| err(format!("edges[{ei}].b: missing required field")))?;
        let a = node(a_v, &format!("edges[{ei}].a"))?;
        let b = node(b_v, &format!("edges[{ei}].b"))?;
        if a == b {
            return Err(err("edges[]: a != b required"));
        }
        let w = match e.get("weight") {
            Some(v) => {
                let w = exact_f64(v).ok_or_else(|| {
                    err(format!(
                        "edges[{ei}].weight: expected finite number (integers <=2^53), got {}",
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
        set.insert(a.clone());
        set.insert(b.clone());
        let key = if a < b { (a, b) } else { (b, a) };
        let entry = wmap.entry(key).or_insert(0.0);
        *entry += w;
        if !entry.is_finite() {
            return Err(err("edges[]: summed weight overflowed finite range"));
        }
    }
    if set.len() > 100_000 {
        return Err(err("nodes: exceeds 100000"));
    }
    let nodes: Vec<String> = set.into_iter().collect();
    let idx: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let mut adj = vec![Vec::new(); nodes.len()];
    let mut elist = Vec::new();
    for ((a, b), w) in &wmap {
        let (ia, ib) = (idx[a], idx[b]);
        adj[ia].push((ib, *w));
        adj[ib].push((ia, *w));
        elist.push((ia, ib, *w));
    }
    Ok(Graph {
        nodes,
        idx,
        adj,
        edges: elist,
    })
}
pub fn communities(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "max_iter"])?;
    let max_iter = match input.get("max_iter") {
        Some(v) => {
            let m = v.as_u64().ok_or_else(|| {
                err(format!(
                    "max_iter: expected positive integer, got {}",
                    shape(v)
                ))
            })?;
            if m == 0 || m > 10000 {
                return Err(err("max_iter: in 1..=10000 required"));
            }
            m as usize
        }
        None => 100,
    };
    let g = parse_graph(input)?;
    let work = max_iter.saturating_mul(g.nodes.len() + 2 * g.edges.len());
    if work > 10_000_000 {
        return Err(err("communities: work cap 10000000 exceeded"));
    }
    let mut labels: Vec<String> = g.nodes.clone();
    let mut seen: HashSet<Vec<String>> = HashSet::from([labels.clone()]);
    let (mut rounds, mut oscillated, mut converged) = (0usize, false, false);
    for _ in 0..max_iter {
        rounds += 1;
        let mut next = labels.clone();
        for (i, adj_i) in g.adj.iter().enumerate() {
            if adj_i.is_empty() {
                continue;
            } // isolated node keeps own label
            let mut votes: BTreeMap<&str, f64> = BTreeMap::new();
            for &(j, w) in adj_i {
                *votes.entry(labels[j].as_str()).or_insert(0.0) += w;
            }
            // max weight; BTreeMap order + strict > gives smallest-label tie-break
            let mut best: Option<(&str, f64)> = None;
            for (lab, w) in &votes {
                if best.is_none_or(|(_, bw)| *w > bw) {
                    best = Some((lab, *w));
                }
            }
            next[i] = best.unwrap().0.to_string();
        }
        if next == labels {
            converged = true;
            break;
        }
        if !seen.insert(next.clone()) {
            oscillated = true;
            labels = next;
            break;
        }
        labels = next;
    }
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, l) in g.nodes.iter().zip(&labels) {
        groups.entry(l.clone()).or_default().push(n.clone());
    }
    let comms: Vec<Value> = groups.values().map(|m| serde_json::json!(m)).collect();
    Ok(
        serde_json::json!({"communities": comms, "community_count": comms.len(),
        "labels": g.nodes.iter().zip(&labels).map(|(n, l)| serde_json::json!({"node": n, "label": l})).collect::<Vec<_>>(),
        "rounds": rounds, "converged": converged, "oscillated": oscillated,
        "note": "deterministic synchronous LPA, smallest-label tie-break; async Raghavan form is order-dependent"}),
    )
}
pub fn score(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "communities"])?;
    let comms_v = field(input, "communities")?;
    let comms = comms_v.as_array().ok_or_else(|| {
        err(format!(
            "communities: expected array, got {}",
            shape(comms_v)
        ))
    })?;
    if comms.len() > 100_000 {
        return Err(err("communities: exceeds 100000"));
    }
    let g = parse_graph(input)?;
    let mut assign: BTreeMap<String, usize> = BTreeMap::new();
    for (ci, c) in comms.iter().enumerate() {
        let members = c.as_array().ok_or_else(|| {
            err(format!(
                "communities[{ci}]: expected array, got {}",
                shape(c)
            ))
        })?;
        if members.is_empty() {
            return Err(err("communities[]: non-empty required"));
        }
        if assign.len() + members.len() > 100_000 {
            return Err(err("communities: members exceed 100000"));
        }
        for (mi, m) in members.iter().enumerate() {
            let n = node(m, &format!("communities[{ci}][{mi}]"))?;
            if !g.idx.contains_key(&n) {
                return Err(err("communities: unknown node"));
            }
            if assign.insert(n.clone(), ci).is_some() {
                return Err(err("communities: node twice"));
            }
        }
    }
    if assign.len() != g.nodes.len() {
        return Err(err("communities: must partition every node exactly once"));
    }
    let m: f64 = g.edges.iter().map(|e| e.2).sum();
    let mut deg = vec![0.0; g.nodes.len()];
    for &(a, b, w) in &g.edges {
        deg[a] += w;
        deg[b] += w;
    }
    let mut internal = vec![0.0; comms.len()];
    let mut dsum = vec![0.0; comms.len()];
    for (n, &ci) in &assign {
        dsum[ci] += deg[g.idx[n]];
    }
    let mut intra_w = 0.0;
    for &(a, b, w) in &g.edges {
        if assign[&g.nodes[a]] == assign[&g.nodes[b]] {
            internal[assign[&g.nodes[a]]] += w;
            intra_w += w;
        }
    }
    // Q = sum_c [ l_c/m - (d_c/2m)^2 ], l_c = internal weight counted once
    if !m.is_finite() || m <= 0.0 {
        return Err(err("score: total weight overflowed finite range"));
    }
    let q: f64 = (0..comms.len())
        .map(|c| internal[c] / m - (dsum[c] / (2.0 * m)).powi(2))
        .sum();
    if !q.is_finite() || !(intra_w / m).is_finite() {
        return Err(err("score: modularity overflowed finite range"));
    }
    Ok(
        serde_json::json!({"modularity": q, "community_count": comms.len(),
        "total_weight": m, "intra_weight": intra_w, "intra_fraction": intra_w / m}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "communities" => communities(input),
        "score" => score(input),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "label-propagation".to_string(), codon: "lb".to_string(),
        version: "1.0.0".to_string(), description: "Deterministic synchronous label-propagation communities (weighted, smallest-label tie-break, oscillation reported) + exact modularity score".to_string(),
        contracts: vec![Contract { op: "communities".to_string(), description: "Label-propagation community partition of an undirected weighted graph".to_string(), input_schema: serde_json::json!({"type":"object","required":["edges"],"additionalProperties":false,"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"string","minLength":1,"maxLength":4096},"b":{"type":"string","minLength":1,"maxLength":4096},"weight":{"type":"number","minimum":0,"default":1.0,"description":">0 exclusive, integers at most 2^53 exact (handler-enforced)"}}}},"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"max_iter":{"type":"integer","minimum":1,"maximum":10000,"default":100}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "score".to_string(), description: "Weighted modularity Q and intra-community weight fraction of a partition".to_string(), input_schema: serde_json::json!({"type":"object","required":["edges","communities"],"additionalProperties":false,"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"string","minLength":1,"maxLength":4096},"b":{"type":"string","minLength":1,"maxLength":4096},"weight":{"type":"number","minimum":0,"default":1.0,"description":">0 exclusive, integers at most 2^53 exact (handler-enforced)"}}}},"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"communities":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"string","minLength":1,"maxLength":4096}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
    fn two_triangles() -> Value {
        serde_json::json!({"edges":[
        {"a":"a1","b":"a2"},{"a":"a2","b":"a3"},{"a":"a1","b":"a3"},
        {"a":"b1","b":"b2"},{"a":"b2","b":"b3"},{"a":"b1","b":"b3"},
        {"a":"a3","b":"b1"}]})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn finds_two_communities() {
        let o = communities(&two_triangles()).unwrap();
        assert_eq!(o["community_count"], 2);
        assert_eq!(o["converged"], true);
        assert_eq!(
            o["communities"],
            serde_json::json!([["a1", "a2", "a3"], ["b1", "b2", "b3"]])
        );
    }
    #[test]
    fn modularity_known_value() {
        // two triangles + bridge: m=7, l_c=3 each, d_c=7 each
        // Q = 2*(3/7 - (7/14)^2) = 2*(0.428571-0.25) = 0.357143
        let mut inp = two_triangles();
        inp["communities"] = serde_json::json!([["a1", "a2", "a3"], ["b1", "b2", "b3"]]);
        let o = score(&inp).unwrap();
        assert!((o["modularity"].as_f64().unwrap() - 0.357142857142857).abs() < 1e-9);
        assert!((o["intra_fraction"].as_f64().unwrap() - 6.0 / 7.0).abs() < 1e-12);
    }
    #[test]
    fn all_in_one_modularity_zero() {
        let mut inp = two_triangles();
        inp["communities"] = serde_json::json!([["a1", "a2", "a3", "b1", "b2", "b3"]]);
        assert!(score(&inp).unwrap()["modularity"].as_f64().unwrap().abs() < 1e-12);
    }
    #[test]
    fn bipartite_oscillation_reported() {
        // single edge: synchronous labels swap forever
        let o = communities(&serde_json::json!({"edges":[{"a":"x","b":"y"}]})).unwrap();
        assert_eq!(o["oscillated"], true);
        assert_eq!(o["converged"], false);
    }
    #[test]
    fn weighted_vote_wins() {
        let o = communities(&serde_json::json!({"edges":[
            {"a":"hub","b":"p","weight":1.0},{"a":"hub","b":"q","weight":5.0},
            {"a":"q","b":"r","weight":5.0},{"a":"r","b":"hub","weight":5.0}]}))
        .unwrap();
        assert_eq!(o["converged"], true);
    }
    #[test]
    fn fail_closed() {
        assert!(communities(&serde_json::json!({"edges":[]})).is_err());
        assert!(communities(&serde_json::json!({"edges":[{"a":"x","b":"x"}]})).is_err());
        assert!(
            communities(&serde_json::json!({"edges":[{"a":"x","b":"y","weight":0.0}]})).is_err()
        );
        let mut inp = two_triangles();
        inp["communities"] = serde_json::json!([["a1", "a2"]]); // incomplete partition
        assert!(score(&inp).is_err());
        inp["communities"] = serde_json::json!([["a1", "a2", "a3", "b1", "b2", "b3", "b3"]]);
        assert!(score(&inp).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
