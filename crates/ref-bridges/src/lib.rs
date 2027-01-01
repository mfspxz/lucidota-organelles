//! ref-bridges (codon `br`) — A08 iterative Tarjan bridges + A15 deterministic stratified holdout, verbatim w1/src/bridges.rs:32-204 + rng.rs; Graph shim only. ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

// ---- Graph shim: same fields/methods the ported code uses, built from
// explicit (n, edges[, node_types, type_names, node_ids]) input. ----
pub const GRAPH_CODE: u8 = 0;
pub const GRAPH_KNOWLEDGE: u8 = 1;
pub fn predicate_name(id: u8) -> &'static str {
    match id {
        0 => "defines",
        1 => "listed_in",
        2 => "parent",
        3 => "contains_link",
        4 => "imports",
        5 => "contains",
        _ => "?",
    }
}
#[derive(Debug, Clone)]
pub struct NodeMeta {
    pub id: String,
    pub graph: u8,
    pub type_id: u8,
    pub status: String,
}
pub struct Graph {
    pub nodes: Vec<NodeMeta>,
    pub type_names: Vec<String>,
    pub edges: Vec<(u32, u32, u8)>,
    pub und_simple: Vec<Vec<u32>>,
    pub und_typed: Vec<Vec<(u32, u8)>>,
}
impl Graph {
    pub fn n_nodes(&self) -> usize {
        self.nodes.len()
    }
    pub fn und_degree(&self, v: usize) -> usize {
        self.und_simple.get(v).map_or(0, |a| a.len())
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.nodes
            .get(v)
            .and_then(|node| self.type_names.get(node.type_id as usize))
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
}

fn invisible(c: char) -> bool {
    // Wave147: extended invisible set (variation selectors incl.
    // supplement, tag chars, Hangul fillers, grapheme joiner, braille
    // blank, ...) passed the earlier identity check.
    c.is_control() || is_invisible(c)
}

/// Wave147: extended invisible set (variation selectors incl.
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
/// Wave147: name the actual JSON shape; missing vs null vs mistyped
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
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn graph_from_input(input: &Value, allow_seed: bool) -> Result<Graph, OrganelleError> {
    if allow_seed {
        check_fields(
            input,
            &["n", "edges", "node_types", "node_ids", "type_names", "seed"],
        )?;
    } else {
        check_fields(
            input,
            &["n", "edges", "node_types", "node_ids", "type_names"],
        )?;
    }
    // Seed optional and node metadata validated before edges: mistyped
    // seed/metadata were masked by malformed edges.
    if allow_seed {
        if let Some(v) = input.get("seed") {
            v.as_u64().ok_or_else(|| {
                err(format!(
                    "seed must be a non-negative integer, got {}",
                    shape(v)
                ))
            })?;
        }
    }
    let n_v = field(input, "n")?;
    let n = n_v.as_u64().ok_or_else(|| {
        err(format!(
            "n must be a non-negative integer, got {}",
            shape(n_v)
        ))
    })? as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let types: Vec<u8> = match input.get("node_types") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("node_types must be an array, got {}", shape(v))))?;
            if a.len() != n {
                return Err(err("node_types must be an array of length n"));
            }
            a.iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_u64()
                        .filter(|t| *t <= 255)
                        .map(|t| t as u8)
                        .ok_or_else(|| {
                            err(format!(
                                "node_types[{i}] must be an integer in [0,255], got {}",
                                shape(v)
                            ))
                        })
                })
                .collect::<Result<Vec<u8>, OrganelleError>>()?
        }
    };
    // Borrowed identity budget (4096/no-control per name, total across
    // node_ids + type_names) before cloning any identity string.
    let mut identity_total = 0usize;
    let mut check_identity = |t: &str, what: &str| -> Result<(), OrganelleError> {
        if t.trim().is_empty()
            || t.trim() != t
            || t.chars().count() > 4096
            || t.chars().any(invisible)
        {
            return Err(err(format!(
                "{what} entries must be non-blank unpadded, at most 4096 chars, no controls"
            )));
        }
        identity_total = identity_total.saturating_add(t.chars().count());
        if identity_total > 1_000_000 {
            return Err(err("identity total chars exceeds 1000000"));
        }
        Ok(())
    };
    let ids: Vec<String> = match input.get("node_ids") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("node_ids must be an array, got {}", shape(v))))?;
            if a.len() != n {
                return Err(err("node_ids must be an array of length n"));
            }
            let mut seen = std::collections::HashSet::new();
            for (i, v) in a.iter().enumerate() {
                let id = v.as_str().ok_or_else(|| {
                    err(format!("node_ids[{i}] must be a string, got {}", shape(v)))
                })?;
                check_identity(id, "node_ids")?;
                if !seen.insert(id) {
                    return Err(err("node_ids must be unique"));
                }
            }
            a.iter().map(|v| v.as_str().unwrap().to_string()).collect()
        }
    };
    let type_names: Vec<String> = match input.get("type_names") {
        // Wave114: node_types beyond the absent default named "?"
        // silently (same class as supplied-names overflow).
        None => {
            if types.iter().any(|t| *t != 0) {
                return Err(err("node_types exceed type_names"));
            }
            vec!["?".to_string()]
        }
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("type_names must be an array, got {}", shape(v))))?;
            if a.is_empty() || a.len() > 100_000 {
                return Err(err("type_names must be 1..=100000 entries"));
            }
            // Wave114: duplicate type names make distinct type ids
            // indistinguishable (node_ids already require uniqueness).
            let mut seen_names = std::collections::HashSet::new();
            for (i, v) in a.iter().enumerate() {
                let t = v.as_str().ok_or_else(|| {
                    err(format!(
                        "type_names[{i}] must be a string, got {}",
                        shape(v)
                    ))
                })?;
                check_identity(t, "type_names")?;
                if !seen_names.insert(t) {
                    return Err(err("type_names must be unique"));
                }
            }
            if types.iter().any(|t| (*t as usize) >= a.len()) {
                return Err(err("node_types exceed type_names"));
            }
            a.iter().map(|v| v.as_str().unwrap().to_string()).collect()
        }
    };
    let nodes = (0..n)
        .map(|i| NodeMeta {
            id: ids.get(i).cloned().unwrap_or_else(|| i.to_string()),
            graph: 0,
            type_id: types.get(i).copied().unwrap_or(0),
            status: String::new(),
        })
        .collect();
    let edges_v = field(input, "edges")?;
    let edge_arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
    if edge_arr.len() > 1_000_000 {
        return Err(err("edges capped at 1000000"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for (ei, e) in edge_arr.iter().enumerate() {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| {
                err(format!(
                    "edges[{ei}] must be [a,b] or [a,b,pred], got {}",
                    shape(e)
                ))
            })?;
        let endpoint = |j: usize| -> Result<u64, OrganelleError> {
            a[j].as_u64().ok_or_else(|| {
                err(format!(
                    "edges[{ei}][{j}] must be a non-negative integer, got {}",
                    shape(&a[j])
                ))
            })
        };
        let (x, y) = (endpoint(0)?, endpoint(1)?);
        let p = if a.len() == 3 {
            a[2].as_u64().filter(|p| *p <= 255).ok_or_else(|| {
                err(format!(
                    "edges[{ei}][2] must be an integer in [0,255], got {}",
                    shape(&a[2])
                ))
            })? as u8
        } else {
            0
        };
        if (x as usize) < n && (y as usize) < n {
            if x != y {
                edges.push((x as u32, y as u32, p));
            }
        } else {
            return Err(err(format!("edges[{ei}] out of range")));
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let mut und_typed: Vec<Vec<(u32, u8)>> = vec![Vec::new(); n];
    for &(s, o, p) in &edges {
        und_typed[s as usize].push((o, p));
        und_typed[o as usize].push((s, p));
    }
    let mut und_simple = Vec::with_capacity(n);
    for adj in und_typed.iter_mut() {
        adj.sort_unstable();
        adj.dedup();
        let mut simple: Vec<u32> = adj.iter().map(|&(v, _)| v).collect();
        simple.dedup();
        und_simple.push(simple);
    }
    Ok(Graph {
        nodes,
        type_names,
        edges,
        und_simple,
        und_typed,
    })
}
#[allow(dead_code)] // verbatim port shim; bridges ops take graph input
fn series_from_input(input: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = input["series"]
        .as_array()
        .ok_or_else(|| err("series required"))?;
    if a.len() > 1_000_000 {
        return Err(err("series too long"));
    }
    a.iter()
        .map(|v| {
            v.as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| err("series must be finite numbers"))
        })
        .collect()
}
// Deterministic RNG (xorshift64*) — no external dependency, fixed seeds make
// every run reproducible. Used for Leiden node order, betweenness source
// sampling, and link-prediction holdout/negative sampling.

#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        // xorshift must never be seeded with 0.
        Self {
            state: if seed == 0 { 0x9E3779B97F4A7C15 } else { seed },
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    #[inline]
    pub fn next_usize(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        (self.next_u64() % (n as u64)) as usize
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        // 53-bit precision uniform in [0, 1).
        ((self.next_u64() >> 11) as f64) * (1.0 / 9007199254740992.0)
    }

    /// Fisher–Yates shuffle, in place.
    pub fn shuffle<T>(&mut self, xs: &mut [T]) {
        let n = xs.len();
        for i in (1..n).rev() {
            let j = self.next_usize(i + 1);
            xs.swap(i, j);
        }
    }

    /// Sample `k` distinct indices from `0..n` (partial Fisher–Yates).
    pub fn sample_distinct(&mut self, n: usize, k: usize) -> Vec<usize> {
        let k = k.min(n);
        let mut idx: Vec<usize> = (0..n).collect();
        for i in 0..k {
            let j = i + self.next_usize(n - i);
            idx.swap(i, j);
        }
        idx.truncate(k);
        idx
    }
}
use std::collections::{BTreeMap, HashSet};
/// Holdout seed — same numeric value as W1's SEED, so the only deliberate
/// difference from W1's holdout is the deterministic predicate order.
pub const HOLDOUT_SEED: u64 = 0x5EED_2026_1119_00A1;
pub const HOLDOUT_FRAC: f64 = 0.10;
/// Separate stream for negative sampling (independent of holdout draws).
pub const NEGATIVE_SEED: u64 = 0xBEEF_2026_1119_0001;
pub const NEG_PER_POS: usize = 10;
/// Cap on the sampled alternate-path analysis (BFS per edge is O(n)).
pub const ALT_PATH_SAMPLE: usize = 200;
/// Cap on the train-edge baseline sample for the temporal comparison.
pub const TRAIN_EDGE_TS_SAMPLE: usize = 20_000;

/// Undirected deduped pairs with the first-seen directed predicate — the
/// same convention as `assembly::u1::undirected_pairs` (3hop-linkpred-r2),
/// so counts agree. (Was: `linkpred::undirected_pairs`; the w1 2-hop
/// module was retired by the W6 3-hop integration, D-L3-1.)
pub fn undirected_pairs(g: &Graph) -> Vec<(u32, u32, u8)> {
    let mut seen = HashSet::new();
    let mut pairs = Vec::new();
    for &(s, o, p) in &g.edges {
        let (a, b) = if s < o { (s, o) } else { (o, s) };
        if seen.insert((a, b)) {
            pairs.push((a, b, p));
        }
    }
    pairs
}

/// Exact bridges of an undirected pair list, iterative Tarjan (disc/low).
/// Edge ids disambiguate parallel traversals; the input must already be
/// deduped to simple pairs.
pub fn find_bridges_from_pairs(n: usize, pairs: &[(u32, u32, u8)]) -> Vec<(u32, u32)> {
    // Wave114: adjacency was allocated for all n (usize::MAX panicked)
    // although bridges depend only on pair endpoints.
    let eff = pairs
        .iter()
        .filter(|&&(a, b, _)| (a as usize) < n && (b as usize) < n)
        .map(|&(a, b, _)| (a.max(b) as usize) + 1)
        .max()
        .unwrap_or(0)
        .min(n);
    let n = eff;
    let mut adj: Vec<Vec<(u32, usize)>> = vec![Vec::new(); n];
    for (eid, &(a, b, _)) in pairs.iter().enumerate() {
        if (a as usize) >= n || (b as usize) >= n {
            continue;
        }
        adj[a as usize].push((b, eid));
        adj[b as usize].push((a, eid));
    }
    let mut disc = vec![u32::MAX; n];
    let mut low = vec![0u32; n];
    let mut timer = 0u32;
    let mut bridges: Vec<(u32, u32)> = Vec::new();
    // Frame: (node, parent edge id, next neighbour index).
    for start in 0..n {
        if disc[start] != u32::MAX {
            continue;
        }
        disc[start] = timer;
        low[start] = timer;
        timer += 1;
        let mut stack: Vec<(usize, usize, usize)> = vec![(start, usize::MAX, 0)];
        while let Some(&(v, parent_edge, idx)) = stack.last() {
            if idx < adj[v].len() {
                stack.last_mut().unwrap().2 += 1;
                let (w, eid) = adj[v][idx];
                if eid == parent_edge {
                    continue;
                }
                let w = w as usize;
                if disc[w] != u32::MAX {
                    // Back edge to an ancestor (a visited descendant has
                    // disc > disc[v] and cannot lower low[v] — no-op).
                    if disc[w] < low[v] {
                        low[v] = disc[w];
                    }
                } else {
                    disc[w] = timer;
                    low[w] = timer;
                    timer += 1;
                    stack.push((w, eid, 0));
                }
            } else {
                stack.pop();
                if let Some(&(pv, _, _)) = stack.last() {
                    if low[v] > disc[pv] {
                        let (a, b) = if pv < v {
                            (pv as u32, v as u32)
                        } else {
                            (v as u32, pv as u32)
                        };
                        bridges.push((a, b));
                    }
                    if low[v] < low[pv] {
                        low[pv] = low[v];
                    }
                }
            }
        }
    }
    bridges.sort_unstable();
    bridges.dedup();
    bridges
}

pub fn find_bridges(g: &Graph) -> Vec<(u32, u32)> {
    find_bridges_from_pairs(g.n_nodes(), &undirected_pairs(g))
}

/// Stratified 10% holdout by predicate, DETERMINISTIC: predicates are
/// visited in ascending id order (BTreeMap), each shuffled with the seeded
/// RNG. W1's version iterated a `HashMap`, whose order varies per process.
/// (train, held) undirected predicate-tagged pairs.
pub type HoldoutPairs = (Vec<(u32, u32, u8)>, Vec<(u32, u32, u8)>);

pub fn stratified_holdout(g: &Graph, seed: u64) -> HoldoutPairs {
    let pairs = undirected_pairs(g);
    let mut by_pred: BTreeMap<u8, Vec<(u32, u32, u8)>> = BTreeMap::new();
    for p in pairs {
        by_pred.entry(p.2).or_default().push(p);
    }
    let mut rng = Rng::new(seed);
    let mut train = Vec::new();
    let mut held = Vec::new();
    for (_pred, mut ps) in by_pred {
        rng.shuffle(&mut ps);
        let k = ((ps.len() as f64) * HOLDOUT_FRAC).round() as usize;
        for (i, pr) in ps.into_iter().enumerate() {
            if i < k {
                held.push(pr);
            } else {
                train.push(pr);
            }
        }
    }
    (train, held)
}

/// Sorted undirected adjacency from a pair list.
pub fn build_adj(n: usize, pairs: &[(u32, u32, u8)]) -> Vec<Vec<u32>> {
    // Wave147: adjacency was allocated for all n (usize::MAX panicked
    // with capacity overflow) although it depends only on pair
    // endpoints; ordinary n keeps the pinned length-n shape.
    let eff = if n > 1_000_000 {
        pairs
            .iter()
            .filter(|&&(a, b, _)| (a as usize) < n && (b as usize) < n)
            .map(|&(a, b, _)| (a.max(b) as usize) + 1)
            .max()
            .unwrap_or(0)
            .min(n)
    } else {
        n
    };
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); eff];
    for &(a, b, _) in pairs {
        if (a as usize) >= eff || (b as usize) >= eff {
            continue;
        }
        adj[a as usize].push(b);
        adj[b as usize].push(a);
    }
    for nbrs in adj.iter_mut() {
        nbrs.sort_unstable();
        nbrs.dedup();
    }
    adj
}

/// Iterative-DFS components over an explicit adjacency (train graph).
/// Returns (component id per node, sizes sorted descending).
pub fn components_from_adj(adj: &[Vec<u32>]) -> (Vec<u32>, Vec<usize>) {
    let n = adj.len();
    let mut comp = vec![u32::MAX; n];
    let mut sizes = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut next_id: u32 = 0;
    for start in 0..n {
        if comp[start] != u32::MAX {
            continue;
        }
        let cid = next_id;
        next_id += 1;
        let mut size = 0usize;
        comp[start] = cid;
        stack.push(start as u32);
        while let Some(v) = stack.pop() {
            size += 1;
            for &w in &adj[v as usize] {
                let w = w as usize;
                if w < n && comp[w] == u32::MAX {
                    comp[w] = cid;
                    stack.push(w as u32);
                }
            }
        }
        sizes.push(size);
    }
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    (comp, sizes)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bridges" => {
            let g = graph_from_input(input, false)?;
            let b = find_bridges(&g);
            Ok(serde_json::json!({"bridges": b, "n_bridges": b.len(),
                "n_pairs": undirected_pairs(&g).len()}))
        }
        "holdout" => {
            let g = graph_from_input(input, true)?;
            let seed = match input.get("seed") {
                None => HOLDOUT_SEED,
                Some(v) => v.as_u64().ok_or_else(|| {
                    err(format!(
                        "seed must be a non-negative integer, got {}",
                        shape(v)
                    ))
                })?,
            };
            let (train, held) = stratified_holdout(&g, seed);
            let fmt = |ps: &[(u32, u32, u8)]| {
                ps.iter()
                    .map(|&(a, b, p)| serde_json::json!([a, b, p]))
                    .collect::<Vec<_>>()
            };
            Ok(serde_json::json!({"train": fmt(&train), "held": fmt(&held),
                "n_train": train.len(), "n_held": held.len(), "frac": HOLDOUT_FRAC}))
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
        name: "bridges".to_string(),
        codon: "br".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference bridges + stratified holdout organelle (inventory A08, A15)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "bridges".to_string(),
                description: "Exact bridges, iterative Tarjan lowlink, undirected; canonical unique node_ids identity; edges capped at 1000000".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","maxLength":4096}},"type_names":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "holdout".to_string(),
                description: "deterministic stratified holdout; holdout frac 0.10; seed default holdout; canonical unique node_ids identity; edges capped at 1000000"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","maxLength":4096}},"type_names":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"seed":{"type":"integer","minimum":0}}}),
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
