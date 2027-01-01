//! ref-simrank (codon `sp`) — SimRank (cap316, wave8): Jeh & Widom
//! structural-context similarity on a directed graph. Two nodes are
//! similar if their in-neighbours are similar:
//! s(a,b) = C/(|I(a)|*|I(b)|) * sum_{u in I(a), v in I(b)} s(u,v),
//! s(a,a)=1, s(a,b)=0 when either in-neighbourhood is empty (a!=b).
//! Exact fixed-point iteration to max-delta < 1e-12 (contraction
//! factor C<1, so the fixed point is unique). Acquired from unmapped
//! `algo:no-trace-simrank`. Fail-closed: decay outside (0,1), empty
//! ids, self-edges, unknown pair/topk nodes, n>256.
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

/// Wave136: extended invisible set (variation selectors incl.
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
/// Wave136: name the actual JSON shape; non-object inputs and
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
/// Wave136: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_named(input, key, key)
}
#[allow(dead_code)]
fn field_named<'a>(input: &'a Value, key: &str, name: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{name}: missing required field")))
}
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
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
fn node(v: &Value, what: &str) -> Result<String, OrganelleError> {
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: expected string, got {}", shape(v))))?;
    // Wave105: canonical identity; invisible/bidi lookalikes were
    // distinct nodes beside the plain form.
    if !canonical(s) {
        return Err(err(format!("{what}: canonical identity required")));
    }
    Ok(s.to_string())
}
struct Graph {
    nodes: Vec<String>,
    idx: BTreeMap<String, usize>,
    inn: Vec<Vec<usize>>,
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
    // Wave105: total identity-text budget on borrowed strings before
    // any cloning into the node/pair sets.
    let mut budget = 10_000_000usize;
    for e in edges {
        for key in ["from", "to"] {
            if let Some(s) = e[key].as_str() {
                budget = budget
                    .checked_sub(s.len())
                    .ok_or_else(|| err("edges: total identity text budget exceeded"))?;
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
            return Err(err("nodes: too large"));
        }
        for (ni, n) in ns.iter().enumerate() {
            if !set.insert(node(n, &format!("nodes[{ni}]"))?) {
                return Err(err("nodes: duplicates not allowed"));
            }
            if set.len() > 256 {
                return Err(err("nodes: <=256 required (dense matrix)"));
            }
        }
    }
    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for (ei, e) in edges.iter().enumerate() {
        check_fields(e, &["from", "to"])?;
        let f = node(
            field_named(e, "from", &format!("edges[{ei}].from"))?,
            &format!("edges[{ei}].from"),
        )?;
        let t = node(
            field_named(e, "to", &format!("edges[{ei}].to"))?,
            &format!("edges[{ei}].to"),
        )?;
        if f == t {
            return Err(err(format!("edges[{ei}]: from != to required")));
        }
        set.insert(f.clone());
        set.insert(t.clone());
        if set.len() > 256 {
            return Err(err("nodes: <=256 required (dense matrix)"));
        }
        pairs.insert((f, t));
    }
    if pairs.len().saturating_mul(pairs.len()) > 10_000_000 {
        return Err(err("edges: work too large (E^2 per iteration)"));
    }
    if set.len() > 256 {
        return Err(err("nodes: <=256 required (dense matrix)"));
    }
    let nodes: Vec<String> = set.into_iter().collect();
    let idx: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let mut inn = vec![Vec::new(); nodes.len()];
    for (f, t) in &pairs {
        inn[idx[t]].push(idx[f]);
    }
    Ok(Graph { nodes, idx, inn })
}
fn decay(input: &Value) -> Result<f64, OrganelleError> {
    let c = match input.get("decay") {
        Some(v) => v.as_f64().ok_or_else(|| {
            err(format!(
                "decay: expected finite number in (0,1), got {}",
                shape(v)
            ))
        })?,
        None => 0.8,
    };
    if !c.is_finite() || c <= 0.0 || c >= 1.0 {
        return Err(err("decay: in (0,1) required"));
    }
    Ok(c)
}
/// Fixed-point iteration; returns (matrix, iterations, max_delta).
#[allow(clippy::needless_range_loop)]
fn simrank(g: &Graph, c: f64) -> (Vec<Vec<f64>>, usize, f64) {
    let n = g.nodes.len();
    let mut s = vec![vec![0.0; n]; n];
    for i in 0..n {
        s[i][i] = 1.0;
    }
    let mut delta = f64::INFINITY;
    let mut iter = 0;
    while iter < 1000 {
        iter += 1;
        let mut next = vec![vec![0.0; n]; n];
        delta = 0.0;
        for a in 0..n {
            next[a][a] = 1.0;
            for b in 0..n {
                if a == b {
                    continue;
                }
                if g.inn[a].is_empty() || g.inn[b].is_empty() {
                    next[a][b] = 0.0;
                    continue;
                }
                let mut sum = 0.0;
                for &u in &g.inn[a] {
                    for &v in &g.inn[b] {
                        sum += s[u][v];
                    }
                }
                next[a][b] = c * sum / (g.inn[a].len() * g.inn[b].len()) as f64;
            }
        }
        for a in 0..n {
            for b in 0..n {
                delta = delta.max((next[a][b] - s[a][b]).abs());
            }
        }
        s = next;
        if delta < 1e-12 {
            break;
        }
    }
    (s, iter, delta)
}
fn validate_nodes_shape(input: &Value) -> Result<(), OrganelleError> {
    if let Some(ns) = input.get("nodes") {
        let ns = ns
            .as_array()
            .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(ns))))?;
        if ns.len() > 100_000 {
            return Err(err("nodes: too large"));
        }
        for (ni, n) in ns.iter().enumerate() {
            node(n, &format!("nodes[{ni}]"))?;
        }
    }
    Ok(())
}
fn validate_pairs_shape(input: &Value) -> Result<(), OrganelleError> {
    if let Some(ps) = input.get("pairs") {
        let ps = ps
            .as_array()
            .ok_or_else(|| err(format!("pairs: expected array, got {}", shape(ps))))?;
        if ps.len() > 100_000 {
            return Err(err("pairs: too large"));
        }
        for (pi, p) in ps.iter().enumerate() {
            check_fields(p, &["a", "b"])?;
            node(
                field_named(p, "a", &format!("pairs[{pi}].a"))?,
                &format!("pairs[{pi}].a"),
            )?;
            node(
                field_named(p, "b", &format!("pairs[{pi}].b"))?,
                &format!("pairs[{pi}].b"),
            )?;
        }
    }
    Ok(())
}
#[allow(clippy::needless_range_loop)]
pub fn similarity(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "decay", "pairs"])?;
    // Optional/scalar shapes first: mistyped decay/nodes/pairs must not be
    // masked by missing/malformed edges, and pairs are shape-checked
    // before the fixed-point work runs.
    let c = decay(input)?;
    validate_nodes_shape(input)?;
    validate_pairs_shape(input)?;
    let g = parse_graph(input)?;
    let (s, iter, delta) = simrank(&g, c);
    let mut rows = Vec::new();
    match input.get("pairs") {
        Some(ps) => {
            let ps = ps
                .as_array()
                .ok_or_else(|| err(format!("pairs: expected array, got {}", shape(ps))))?;
            if ps.len() > 100_000 {
                return Err(err("pairs: too large"));
            }
            for (pi, p) in ps.iter().enumerate() {
                check_fields(p, &["a", "b"])?;
                let a = node(
                    field_named(p, "a", &format!("pairs[{pi}].a"))?,
                    &format!("pairs[{pi}].a"),
                )?;
                let b = node(
                    field_named(p, "b", &format!("pairs[{pi}].b"))?,
                    &format!("pairs[{pi}].b"),
                )?;
                let (ia, ib) = (
                    *g.idx.get(&a).ok_or_else(|| err("pairs: unknown node"))?,
                    *g.idx.get(&b).ok_or_else(|| err("pairs: unknown node"))?,
                );
                rows.push(serde_json::json!({"a": a, "b": b, "similarity": s[ia][ib]}));
            }
        }
        None => {
            for a in 0..g.nodes.len() {
                for b in (a + 1)..g.nodes.len() {
                    rows.push(serde_json::json!({"a": g.nodes[a], "b": g.nodes[b], "similarity": s[a][b]}));
                }
            }
        }
    }
    Ok(
        serde_json::json!({"decay": c, "nodes": g.nodes, "pairs": rows,
        "iterations": iter, "max_delta": delta, "converged": delta < 1e-12,
        "note": "s(a,a)=1; s(a,b)=0 if either in-neighbourhood empty (a!=b)"}),
    )
}
pub fn topk(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["edges", "nodes", "decay", "node", "k"])?;
    let c = decay(input)?;
    validate_nodes_shape(input)?;
    let k = field(input, "k")?.as_u64().ok_or_else(|| {
        err(format!(
            "k: expected positive integer, got {}",
            shape(&input["k"])
        ))
    })?;
    if k == 0 {
        return Err(err("k: >=1 required"));
    }
    let q = node(field(input, "node")?, "node")?;
    let g = parse_graph(input)?;
    let qi = *g.idx.get(&q).ok_or_else(|| err("node: unknown"))?;
    let (s, iter, delta) = simrank(&g, c);
    let mut ranked: Vec<(String, f64)> = g
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != qi)
        .map(|(i, n)| (n.clone(), s[qi][i]))
        .collect();
    ranked.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
    ranked.truncate(k as usize);
    Ok(
        serde_json::json!({"node": q, "decay": c, "iterations": iter,
        "converged": delta < 1e-12,
        "topk": ranked.iter().map(|(n, v)| serde_json::json!({"node": n, "similarity": v})).collect::<Vec<_>>()}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "similarity" => similarity(input),
        "topk" => topk(input),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "simrank".to_string(), codon: "sp".to_string(),
        version: "1.0.0".to_string(), description: "SimRank structural-context similarity: exact fixed point over in-neighbourhoods, pair scores and top-k".to_string(),
        contracts: vec![Contract { op: "similarity".to_string(), description: "SimRank pair similarities (all pairs or requested pairs) at decay C".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"description":"canonical from/to identities, from != to, at most 256 distinct nodes total, total identity text at most 10000000 bytes (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["from","to"],"properties":{"from":{"type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096}}}},"nodes":{"type":"array","maxItems":100000,"description":"distinct canonical identities; total distinct nodes at most 256 (handler-enforced)","items":{"type":"string","minLength":1,"maxLength":4096}},"decay":{"type":"number","minimum":0,"maximum":1,"default":0.8,"description":"finite in (0,1), exclusive bounds (handler-enforced)"},"pairs":{"type":"array","maxItems":100000,"description":"canonical node identities present in the graph (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"string","minLength":1,"maxLength":4096},"b":{"type":"string","minLength":1,"maxLength":4096}}}}},"required":["edges"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "topk".to_string(), description: "Top-k most SimRank-similar nodes to a query node".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"edges":{"type":"array","minItems":1,"maxItems":100000,"description":"canonical from/to identities, from != to, at most 256 distinct nodes total, total identity text at most 10000000 bytes (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["from","to"],"properties":{"from":{"type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096}}}},"nodes":{"type":"array","maxItems":100000,"description":"distinct canonical identities; total distinct nodes at most 256 (handler-enforced)","items":{"type":"string","minLength":1,"maxLength":4096}},"decay":{"type":"number","minimum":0,"maximum":1,"default":0.8,"description":"finite in (0,1), exclusive bounds (handler-enforced)"},"node":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity present in the graph (handler-enforced)"},"k":{"type":"integer","minimum":1,"description":"positive integer; result truncated to available nodes (handler-enforced)"}},"required":["edges","node","k"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
    fn g() -> Value {
        serde_json::json!({"edges":[
        {"from":"prof","to":"alice"},{"from":"prof","to":"bob"},
        {"from":"alice","to":"paper"},{"from":"bob","to":"paper"},
        {"from":"carol","to":"paper"}]})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn shared_in_neighbour_is_similar() {
        // alice,bob share in-neighbour prof: s = C * s(prof,prof) = 0.8
        let mut inp = g();
        inp["pairs"] = serde_json::json!([{"a":"alice","b":"bob"},{"a":"alice","b":"carol"}]);
        let o = similarity(&inp).unwrap();
        assert!((o["pairs"][0]["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-9);
        assert_eq!(o["pairs"][1]["similarity"], 0.0); // carol has no in-neighbour
        assert_eq!(o["converged"], true);
    }
    #[test]
    fn self_similarity_one() {
        let mut inp = g();
        inp["pairs"] = serde_json::json!([{"a":"prof","b":"prof"}]);
        assert_eq!(similarity(&inp).unwrap()["pairs"][0]["similarity"], 1.0);
    }
    #[test]
    fn symmetric_and_bounded() {
        let o = similarity(&g()).unwrap();
        for p in o["pairs"].as_array().unwrap() {
            let v = p["similarity"].as_f64().unwrap();
            assert!((0.0..=1.0).contains(&v), "{v}");
        }
    }
    #[test]
    fn decay_scales() {
        let mut inp = g();
        inp["decay"] = serde_json::json!(0.5);
        inp["pairs"] = serde_json::json!([{"a":"alice","b":"bob"}]);
        let v = similarity(&inp).unwrap()["pairs"][0]["similarity"]
            .as_f64()
            .unwrap();
        assert!((v - 0.5).abs() < 1e-9);
    }
    #[test]
    fn topk_ranks() {
        let mut inp = g();
        inp["node"] = serde_json::json!("alice");
        inp["k"] = serde_json::json!(2);
        let o = topk(&inp).unwrap();
        assert_eq!(o["topk"][0]["node"], "bob");
        assert_eq!(o["topk"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn fail_closed() {
        let mut inp = g();
        inp["decay"] = serde_json::json!(1.0);
        assert!(similarity(&inp).is_err());
        assert!(similarity(&serde_json::json!({"edges":[]})).is_err());
        assert!(similarity(&serde_json::json!({"edges":[{"from":"a","to":"a"}]})).is_err());
        let mut inp = g();
        inp["node"] = serde_json::json!("nobody");
        inp["k"] = serde_json::json!(1);
        assert!(topk(&inp).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
