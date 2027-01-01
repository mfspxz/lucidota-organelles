//! ref-mistletoe (codon `mi`) — exact port of
//! remote-migrations/diogenes/ALGOS/mistletoe_graph.py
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

/// Wave145: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave145: name the actual JSON shape; missing vs null vs mistyped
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
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
            shape(v)
        ))
    })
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
fn str_list_named(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{name}[{i}] must be a string, got {}", shape(x))))
        })
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    str_list_named(v, "value")
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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

fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn padded(s: &str) -> bool {
    s.trim() != s
}
fn invisible(c: char) -> bool {
    // Wave113/145: bidi/invisible lookalikes passed earlier checks.
    c.is_control() || is_invisible(c)
}
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 4096 || s.chars().any(invisible) {
        return Err(err(format!("{what} exceeds 4096 chars or has controls")));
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

use std::collections::BTreeMap;
type Graph = (Vec<String>, BTreeMap<String, Vec<String>>);
fn graph(input: &Value) -> Result<Graph, OrganelleError> {
    // Borrowed shape caps before cloning/converting any string: a
    // mistyped entry masked the cap errors.
    let nodes_arr = field(input, "nodes")?.as_array().ok_or_else(|| {
        err(format!(
            "nodes must be an array, got {}",
            shape(&input["nodes"])
        ))
    })?;
    if nodes_arr.len() > 100_000 {
        return Err(err("nodes exceeds 100000 entries"));
    }
    if let Some(obj) = input["adj"].as_object() {
        let mut total: usize = 0;
        for v in obj.values() {
            if let Some(a) = v.as_array() {
                total = total.saturating_add(a.len());
            }
        }
        if total > 100_000 {
            return Err(err("adj exceeds 100000 edges"));
        }
    }
    let nodes = str_list_named(field(input, "nodes")?, "nodes")?;
    let mut total_id_chars: usize = 0;
    for n in &nodes {
        if n.trim().is_empty() || padded(n) {
            return Err(err("nodes[]: non-blank unpadded id required"));
        }
        cap_str(n, "nodes[]")?;
        total_id_chars = total_id_chars.saturating_add(n.chars().count());
    }
    if total_id_chars > 1_000_000 {
        return Err(err("nodes identity exceeds 1000000 total chars"));
    }
    let node_set: std::collections::BTreeSet<&str> = nodes.iter().map(|s| s.as_str()).collect();
    if node_set.len() != nodes.len() {
        return Err(err("nodes must be unique"));
    }
    let obj = field(input, "adj")?.as_object().ok_or_else(|| {
        err(format!(
            "adj must be an object, got {}",
            shape(&input["adj"])
        ))
    })?;
    let mut adj = BTreeMap::new();
    let mut total_edges = 0usize;
    for (k, v) in obj {
        if !node_set.contains(k.as_str()) {
            return Err(err("adj key must be a node"));
        }
        let nbrs = str_list_named(v, &format!("adj.{}", echo(k)))?;
        total_edges += nbrs.len();
        if total_edges > 100_000 {
            return Err(err("adj exceeds 100000 edges"));
        }
        if nbrs.iter().any(|n| !node_set.contains(n.as_str())) {
            return Err(err("adj neighbour must be a node"));
        }
        let uniq: std::collections::BTreeSet<&str> = nbrs.iter().map(|s| s.as_str()).collect();
        if uniq.len() != nbrs.len() {
            return Err(err("adj neighbours must be unique"));
        }
        adj.insert(k.clone(), nbrs);
    }
    Ok((nodes, adj))
}
fn pagerank(
    nodes: &[String],
    adj: &BTreeMap<String, Vec<String>>,
    damping: f64,
    iterations: i64,
    tolerance: f64,
) -> Vec<(String, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut rank: BTreeMap<String, f64> = nodes
        .iter()
        .map(|id| (id.clone(), 1.0 / n as f64))
        .collect();
    for _ in 0..iterations {
        let dangling: f64 = nodes
            .iter()
            .filter(|id| adj.get(*id).is_none_or(|a| a.is_empty()))
            .map(|id| rank[id])
            .sum();
        let mut new_rank = BTreeMap::new();
        for nid in nodes {
            let mut incoming = 0.0;
            if let Some(nbrs) = adj.get(nid) {
                for nbr in nbrs {
                    let out_deg = adj.get(nbr).map_or(0, |a| a.len());
                    if out_deg > 0 {
                        incoming += rank[nbr] / out_deg as f64;
                    }
                }
            }
            new_rank.insert(
                nid.clone(),
                (1.0 - damping) / n as f64 + damping * (incoming + dangling / n as f64),
            );
        }
        let diff: f64 = nodes.iter().map(|id| (new_rank[id] - rank[id]).abs()).sum();
        rank = new_rank;
        if diff < tolerance {
            break;
        }
    }
    let mut out: Vec<(String, f64)> = rank.into_iter().collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    out
}
fn degree(nodes: &[String], adj: &BTreeMap<String, Vec<String>>) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = nodes
        .iter()
        .map(|id| (id.clone(), adj.get(id).map_or(0, |a| a.len()) as i64))
        .collect();
    // Wave145: ties depended on input node order; canonical name order.
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
fn components(nodes: &[String], adj: &BTreeMap<String, Vec<String>>) -> Vec<Vec<String>> {
    // Wave113: directed BFS made the partition depend on node order
    // (b before a split an a-b edge); components are undirected.
    let mut und: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (k, nbrs) in adj {
        for n in nbrs {
            und.entry(k.clone()).or_default().push(n.clone());
            und.entry(n.clone()).or_default().push(k.clone());
        }
    }
    let adj = &und;
    let mut visited: std::collections::BTreeSet<String> = Default::default();
    let mut comps = Vec::new();
    for start in nodes {
        if visited.contains(start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut queue: std::collections::VecDeque<String> = [start.clone()].into_iter().collect();
        visited.insert(start.clone());
        while let Some(v) = queue.pop_front() {
            comp.push(v.clone());
            if let Some(nbrs) = adj.get(&v) {
                for nbr in nbrs {
                    if visited.insert(nbr.clone()) {
                        queue.push_back(nbr.clone());
                    }
                }
            }
        }
        comp.sort();
        comps.push(comp);
    }
    // Wave145: equal-size components depended on input node order.
    comps.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| a.first().cmp(&b.first()))
    });
    comps
}
fn py_round8(x: f64) -> f64 {
    nz((x * 1e8).round_ties_even() / 1e8)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "pagerank" | "degree" | "components" | "scores" => {
            let allowed: &[&str] = match op {
                "pagerank" => &["nodes", "adj", "damping", "iterations", "tolerance"],
                "scores" => &[
                    "nodes",
                    "adj",
                    "damping",
                    "iterations",
                    "tolerance",
                    "generated_at",
                    "source",
                    "edge_count",
                ],
                _ => &["nodes", "adj"],
            };
            check_fields(input, allowed)?;
            // Optionals/passthrough first: mistyped values were masked
            // by malformed graph errors (scores validated them only
            // after the pagerank work).
            let mut damping = 0.85;
            let mut iterations: i64 = 100;
            let mut tolerance = 1e-6;
            let mut source = "supplied".to_string();
            let mut edge_count: Option<i64> = None;
            let mut generated_at = Value::Null;
            if op == "pagerank" || op == "scores" {
                damping = num_or(input, "damping", 0.85)?;
                if !(0.0..=1.0).contains(&damping) {
                    return Err(err("damping must be in [0,1]"));
                }
                iterations = match input.get("iterations") {
                    None => 100,
                    Some(v) => v
                        .as_i64()
                        .filter(|i| (0..=10000).contains(i))
                        .ok_or_else(|| {
                            err(format!(
                                "iterations must be int in [0,10000], got {}",
                                shape(v)
                            ))
                        })?,
                };
                tolerance = num_or(input, "tolerance", 1e-6)?;
                if tolerance < 0.0 {
                    return Err(err("tolerance must be >= 0"));
                }
            }
            if op == "scores" {
                source = match input.get("source") {
                    None => "supplied".to_string(),
                    Some(v) => {
                        let s = v
                            .as_str()
                            .filter(|s| !s.trim().is_empty() && !padded(s))
                            .ok_or_else(|| {
                                err(format!(
                                    "source must be non-blank unpadded string, got {}",
                                    shape(v)
                                ))
                            })?;
                        cap_str(s, "source")?;
                        s.to_string()
                    }
                };
                edge_count = match input.get("edge_count") {
                    None => None,
                    Some(v) => Some(
                        v.as_i64()
                            .filter(|i| *i >= 0 && *i <= 9_007_199_254_740_992)
                            .ok_or_else(|| {
                                err(format!(
                                    "edge_count must be non-negative integer within 2^53, got {}",
                                    shape(v)
                                ))
                            })?,
                    ),
                };
                generated_at = match input.get("generated_at") {
                    None => Value::Null,
                    Some(v) => {
                        let s = v
                            .as_str()
                            .filter(|s| !s.trim().is_empty() && !padded(s))
                            .ok_or_else(|| {
                                err(format!(
                                    "generated_at must be non-blank unpadded string, got {}",
                                    shape(v)
                                ))
                            })?;
                        cap_str(s, "generated_at")?;
                        Value::String(s.to_string())
                    }
                };
            }
            let (nodes, adj) = graph(input)?;
            if op == "degree" {
                let dc = degree(&nodes, &adj);
                let dc_obj: serde_json::Map<String, Value> = dc
                    .iter()
                    .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                    .collect();
                return Ok(serde_json::json!({"degree_centrality": dc_obj}));
            }
            if op == "components" {
                return Ok(serde_json::json!(
                    {"connected_components": components(&nodes, &adj)}));
            }
            let edge_total: usize = adj.values().map(|a| a.len()).sum();
            // Wave113: each iteration clones every id into a fresh
            // BTreeMap; the cap counted nodes+edges only.
            let id_chars: usize = nodes.iter().map(|n| n.chars().count()).sum();
            if (iterations as usize).saturating_mul(nodes.len() + edge_total + id_chars)
                > 10_000_000
            {
                return Err(err("pagerank work exceeds 10000000"));
            }
            let pr = pagerank(&nodes, &adj, damping, iterations, tolerance);
            let pr_obj: serde_json::Map<String, Value> = pr
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(nz(*v))))
                .collect();
            if op == "pagerank" {
                return Ok(serde_json::json!({"pagerank": pr_obj}));
            }
            // Passthrough fields validated before the graph (above);
            // absent edge_count recomputes from the supplied graph.
            let edge_count = edge_count.unwrap_or(edge_total as i64 / 2);
            let dc = degree(&nodes, &adj);
            let cc = components(&nodes, &adj);
            let dc_obj: serde_json::Map<String, Value> = dc
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                .collect();
            Ok(serde_json::json!({
                "generated_at": generated_at,
                "source": source,
                "node_count": nodes.len(),
                "edge_count": edge_count,
                "component_count": cc.len(),
                "pagerank": pr_obj, "degree_centrality": dc_obj,
                "connected_components": cc,
                "top10_pagerank": pr.iter().take(10).map(|(n, s)|
                    serde_json::json!({"node": n, "score": py_round8(*s)}))
                    .collect::<Vec<_>>(),
                "top10_degree": dc.iter().take(10).map(|(n, d)|
                    serde_json::json!({"node": n, "degree": d}))
                    .collect::<Vec<_>>()}))
        }
        "load" => {
            check_fields(input, &[])?;
            Err(err(
                "psql graph loaders not ported; supply nodes/adj explicitly",
            ))
        }
        _ => Err(OrganelleError::new(
            "not_found",
            format!("unknown op {}", echo(op)),
        )),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "mistletoe".to_string(),
        codon: "mi".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference mistletoe graph organelle (ALGOS mistletoe_graph.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "pagerank".to_string(),
                description: "Mistletoe PageRank variant; handler-enforced: canonical unique nodes, adj keys and neighbours are nodes, unique adj neighbours, 10000000 pagerank work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","adj"],"properties":{"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"adj":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}},"damping":{"type":"number","minimum":0,"maximum":1,"default":0.85},"iterations":{"type":"integer","minimum":0,"maximum":10000,"default":100},"tolerance":{"type":"number","minimum":0,"default":1e-6}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "degree".to_string(),
                description: "Degree centrality; handler-enforced: canonical unique nodes, adj keys and neighbours are nodes, unique adj neighbours".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","adj"],"properties":{"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"adj":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "components".to_string(),
                description: "Connected components; handler-enforced: canonical unique nodes, adj keys and neighbours are nodes, unique adj neighbours".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","adj"],"properties":{"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"adj":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "scores".to_string(),
                description: "run_mistletoe_scores composition, graph supplied; handler-enforced: canonical unique nodes, adj keys and neighbours are nodes, unique adj neighbours, canonical source identity, canonical generated_at identity, edge_count within 2^53, 10000000 pagerank work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["nodes","adj"],"properties":{"nodes":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"adj":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}},"damping":{"type":"number","minimum":0,"maximum":1,"default":0.85},"iterations":{"type":"integer","minimum":0,"maximum":10000,"default":100},"tolerance":{"type":"number","minimum":0,"default":1e-6},"generated_at":{"type":"string","maxLength":4096},"source":{"type":"string","maxLength":4096,"default":"supplied"},"edge_count":{"type":"integer","minimum":0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "load".to_string(),
                description: "psql loaders (rejected); handler-enforced: always rejected".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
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
