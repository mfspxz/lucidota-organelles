//! ref-linkpred (codon `lp`) — A10 CN/Adamic-Adar/RA scores + A11 hub-capped 2-hop candidates (+ evaluate/predict), verbatim pattern-analysis-10x/waves/w1/retired/linkpred.rs:24-413 + rng.rs; Graph shim only (edge_stable_id sha256 identical). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
/// Wave96: bounded/masked error echo; invisible/format identity check.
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
/// Wave131: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave96 set let these mint distinct identities
/// and leak through error echoes.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
/// Wave131: missing vs null vs mistyped are distinct error classes.
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn req_field<'a>(input: &'a Value, field: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(field) {
        None => Err(err(format!("{field}: missing required field"))),
        Some(v) if v.is_null() => Err(err(format!("{field}: null not allowed"))),
        Some(v) => Ok(v),
    }
}
fn canonical_id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{what}: object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
fn integral_u64(v: &Value) -> Option<u64> {
    // Integral floats (2.0) from JSON producers were refused (wave63);
    // non-integral/negative/beyond-exact-range still rejected.
    if let Some(u) = v.as_u64() {
        return Some(u);
    }
    match v.as_f64() {
        Some(x) if x >= 0.0 && x.fract() == 0.0 && x <= 9_007_199_254_740_992.0 => Some(x as u64),
        _ => None,
    }
}

// ---- Graph shim: same fields/methods the ported code uses, built from
// explicit (n, edges[, node_types, type_names, node_ids]) input. ----
pub const GRAPH_CODE: u8 = 0;
pub const GRAPH_KNOWLEDGE: u8 = 1;
pub const PRED_DEFINES: u8 = 0;
pub const PRED_LISTED_IN: u8 = 1;
pub const PRED_PARENT: u8 = 2;
pub const PRED_CONTAINS_LINK: u8 = 3;
pub const PRED_IMPORTS: u8 = 4;
pub const PRED_CONTAINS: u8 = 5;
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
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 15) as usize] as char);
    }
    s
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
        self.und_simple[v].len()
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.type_names
            .get(self.nodes[v].type_id as usize)
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
    pub fn edge_stable_id(subject: &str, predicate: &str, object: &str) -> String {
        use sha2::Digest;
        let canon =
            serde_json::json!({"object": object, "predicate": predicate, "subject": subject});
        let mut h = sha2::Sha256::new();
        h.update(canon.to_string().as_bytes());
        hex_encode(&h.finalize())
    }
}
pub const MAX_EDGES: usize = 1_000_000;
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    if !input.is_object() {
        return Err(err("input object required"));
    }
    let n_v = req_field(input, "n")?;
    let n = integral_u64(n_v)
        .ok_or_else(|| err(format!("n: integer required, got {}", type_name(n_v))))?
        as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let edges_v = req_field(input, "edges")?;
    let edge_arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges: array required, got {}", type_name(edges_v))))?;
    if edge_arr.len() > MAX_EDGES {
        return Err(err("edges out of range"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for (ei, e) in edge_arr.iter().enumerate() {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| {
                err(format!(
                    "edges[{ei}]: [a,b] or [a,b,pred] required, got {}",
                    type_name(e)
                ))
            })?;
        for (j, x) in a.iter().enumerate() {
            if integral_u64(x).is_none() {
                return Err(err(format!(
                    "edges[{ei}][{j}]: integer required, got {}",
                    type_name(x)
                )));
            }
        }
        let (x, y) = (integral_u64(&a[0]), integral_u64(&a[1]));
        // Present pred must be an exact u8: mistyped/truncated values were
        // silently defaulted to 0 / wrapped modulo 256 (wave32).
        let p = if a.len() == 3 {
            integral_u64(&a[2])
                .filter(|p| *p <= 255)
                .ok_or_else(|| err("pred must be integer 0..=255"))? as u8
        } else {
            0
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x != y {
                    edges.push((x as u32, y as u32, p));
                }
            }
            _ => return Err(err("edge out of range")),
        }
    }
    edges.sort_unstable();
    edges.dedup();
    // Present node_types/node_ids must be exact-length typed arrays;
    // absent keeps the historical defaults (type 0, id = index).
    let types: Vec<u8> = match input.get("node_types") {
        None => Vec::new(),
        Some(v) if v.is_null() => return Err(err("node_types: null not allowed")),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err("node_types array required"))?;
            if a.len() != n {
                return Err(err("node_types length must equal n"));
            }
            a.iter()
                .enumerate()
                .map(|(i, v)| {
                    integral_u64(v)
                        .filter(|t| *t <= 255)
                        .map(|t| t as u8)
                        .ok_or_else(|| {
                            err(format!(
                                "node_types[{i}]: integer 0..=255 required, got {}",
                                type_name(v)
                            ))
                        })
                })
                .collect::<Result<_, _>>()?
        }
    };
    let ids: Vec<String> = match input.get("node_ids") {
        None => Vec::new(),
        Some(v) if v.is_null() => return Err(err("node_ids: null not allowed")),
        Some(v) => {
            let a = v.as_array().ok_or_else(|| err("node_ids array required"))?;
            if a.len() != n {
                return Err(err("node_ids length must equal n"));
            }
            // Wave96: total id text budget before cloning.
            let mut total: usize = 0;
            for v in a {
                total += v.as_str().map_or(0, |s| s.len());
                if total > 8 * 1024 * 1024 {
                    return Err(err("node_ids: total id text budget 8MiB exceeded"));
                }
            }
            let ids: Vec<String> = a
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_str()
                        .filter(|s| s.len() <= 256)
                        .map(|s| s.to_string())
                        .ok_or_else(|| {
                            err(format!(
                                "node_ids[{i}]: string <=256 bytes required, got {}",
                                type_name(v)
                            ))
                        })
                })
                .collect::<Result<_, _>>()?;
            // Duplicate/padded/blank/control ids made predict rows and
            // their edge_stable_id indistinguishable (wave63). Internal
            // spaces remain legitimate identities.
            let mut seen = std::collections::HashSet::new();
            for id in &ids {
                if !canonical_id(id) || !seen.insert(id.as_str()) {
                    return Err(err("node_ids must be unique canonical ids"));
                }
            }
            ids
        }
    };
    let type_names_supplied = input.get("type_names").is_some();
    let type_names: Vec<String> = match input.get("type_names") {
        None => vec!["?".to_string()],
        Some(v) if v.is_null() => return Err(err("type_names: null not allowed")),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err("type_names array required"))?;
            if a.len() > 256 {
                return Err(err("type_names out of range"));
            }
            let names: Vec<String> = a
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_str()
                        .filter(|s| s.len() <= 256)
                        .map(|s| s.to_string())
                        .ok_or_else(|| {
                            err(format!(
                                "type_names[{i}]: string <=256 bytes required, got {}",
                                type_name(v)
                            ))
                        })
                })
                .collect::<Result<_, _>>()?;
            // Wave96: duplicate/invisible/padded type names minted
            // indistinguishable types.
            let mut seen = std::collections::HashSet::new();
            for name in &names {
                if !canonical_id(name) || !seen.insert(name.as_str()) {
                    return Err(err("type_names must be unique canonical names"));
                }
            }
            names
        }
    };
    // A type_id beyond the supplied type_names silently resolved to
    // "?" downstream; reject when type_names was supplied (wave63).
    // Absent type_names keeps the historical default.
    if type_names_supplied && types.iter().any(|t| (*t as usize) >= type_names.len()) {
        return Err(err("node_types: type_id beyond type_names"));
    }
    let nodes = (0..n)
        .map(|i| NodeMeta {
            id: ids.get(i).cloned().unwrap_or_else(|| i.to_string()),
            graph: 0,
            type_id: types.get(i).copied().unwrap_or(0),
            status: String::new(),
        })
        .collect();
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
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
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
pub const HOLDOUT_FRAC: f64 = 0.10;
pub const CAND_DEGREE_CAP: usize = 2000;
pub const CAND_CAP: usize = 5_000_000;
pub const NEG_PER_POS: usize = 10;
pub const TOP_PER_MODEL: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct ModelEval {
    pub model: String,
    pub auc: f64,
    pub precision_at_100: f64,
    pub precision_at_1000: f64,
    pub precision_at_10000: f64,
    pub n_positives_in_candidates: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinkPredEval {
    pub n_pairs_total: usize,
    pub n_train_pairs: usize,
    pub n_held_out: usize,
    pub n_candidates: usize,
    pub n_candidates_skipped_hub: u64,
    pub candidates_truncated: bool,
    pub held_out_in_candidates: usize,
    pub coverage: f64,
    /// Cap-independent recall ceiling: held-out pairs sharing >=1 common
    /// neighbour in the train graph (checked directly per pair, not via
    /// the capped candidate set).
    pub held_out_with_common_neighbour: usize,
    pub coverage_exact: f64,
    pub models: Vec<ModelEval>,
    pub seconds: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PredictedLink {
    pub id: String,
    pub subject: String,
    pub object: String,
    pub subject_type: String,
    pub object_type: String,
    pub predicate: String, // always PREDICTED_LINK
    pub score: f64,
    pub model: String,
    pub common_neighbours: usize,
    pub date: String,
    pub run_id: String,
}

/// Undirected pair set from the directed edge list.
fn undirected_pairs(g: &Graph) -> Vec<(u32, u32, u8)> {
    let mut seen = std::collections::HashSet::new();
    let mut pairs = Vec::new();
    for &(s, o, p) in &g.edges {
        if s == o || (s as usize) >= g.n_nodes() || (o as usize) >= g.n_nodes() {
            continue; // inconsistent public Graph: never index out of range
        }
        let (a, b) = if s < o { (s, o) } else { (o, s) };
        if seen.insert((a, b)) {
            pairs.push((a, b, p));
        }
    }
    pairs
}

/// Build undirected adjacency (sorted neighbour lists) from a pair list.
fn build_adj(n: usize, pairs: &[(u32, u32, u8)]) -> Vec<Vec<u32>> {
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(a, b, _) in pairs {
        adj[a as usize].push(b);
        adj[b as usize].push(a);
    }
    for nbrs in adj.iter_mut() {
        nbrs.sort_unstable();
        nbrs.dedup();
    }
    adj
}

fn is_adjacent(adj: &[Vec<u32>], a: usize, b: usize) -> bool {
    adj[a].binary_search(&(b as u32)).is_ok()
}

/// CN / AA / RA scores for pair (a, b) given adjacency + degrees.
fn scores(adj: &[Vec<u32>], a: usize, b: usize) -> (f64, f64, f64, usize) {
    let (na, nb) = (&adj[a], &adj[b]);
    // Two-pointer intersection over sorted lists.
    let (mut i, mut j) = (0usize, 0usize);
    let (mut cn, mut aa, mut ra) = (0usize, 0f64, 0f64);
    while i < na.len() && j < nb.len() {
        match na[i].cmp(&nb[j]) {
            std::cmp::Ordering::Equal => {
                let w = na[i] as usize;
                let d = adj[w].len() as f64;
                cn += 1;
                if d > 1.0 {
                    aa += 1.0 / d.ln();
                }
                ra += 1.0 / d;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    (cn as f64, aa, ra, cn)
}

/// Generate 2-hop candidate pairs (non-adjacent) with degree + total caps.
/// Returns (candidates, skipped_hub_pairs, truncated).
/// Inner-iteration budget for candidate generation (wave63): the
/// degree/total caps alone admitted sum-of-squared-degrees work in the
/// billions at the edge cap. Over-budget stops and reports truncated.
pub const CANDIDATE_WORK_BUDGET: u64 = 16_000_000;
fn candidates(adj: &[Vec<u32>], rng: &mut Rng) -> (Vec<(u32, u32)>, u64, bool) {
    let mut work: u64 = 0;
    let n = adj.len();
    let mut set: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    let mut skipped: u64 = 0;
    // Deterministic node order (shuffled with the seeded RNG so the cap,
    // if hit, truncates fairly across the graph rather than by id order).
    let mut order: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut order);
    for &u in &order {
        for &v in &adj[u] {
            let v = v as usize;
            // The explosion is at the midpoint: a hub with degree d
            // generates O(d) work per start node. Skip hub midpoints and
            // count the skipped traversals (the pairs lost are bounded by
            // skipped * max hub degree, reported as-is).
            if adj[v].len() > CAND_DEGREE_CAP {
                skipped += 1;
                continue;
            }
            work += adj[v].len() as u64;
            if work > CANDIDATE_WORK_BUDGET {
                let mut v: Vec<(u32, u32)> = set.into_iter().collect();
                v.sort_unstable();
                return (v, skipped, true);
            }
            for &w in &adj[v] {
                let w = w as usize;
                if w == u || is_adjacent(adj, u, w) {
                    continue;
                }
                let (a, b) = if u < w {
                    (u as u32, w as u32)
                } else {
                    (w as u32, u as u32)
                };
                set.insert((a, b));
                if set.len() >= CAND_CAP {
                    let mut v: Vec<(u32, u32)> = set.into_iter().collect();
                    v.sort_unstable();
                    return (v, skipped, true);
                }
            }
        }
    }
    {
        // Wave96: sorted — HashSet order leaked into negative sampling.
        let mut v: Vec<(u32, u32)> = set.into_iter().collect();
        v.sort_unstable();
        (v, skipped, false)
    }
}

/// AUC via Mann–Whitney U on (positive scores, negative scores).
fn auc(pos: &[f64], neg: &[f64]) -> f64 {
    if pos.is_empty() || neg.is_empty() {
        return f64::NAN;
    }
    let mut all: Vec<(f64, bool)> = Vec::with_capacity(pos.len() + neg.len());
    for &s in pos {
        all.push((s, true));
    }
    for &s in neg {
        all.push((s, false));
    }
    // Sort ascending; average ranks for ties.
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut rank_sum_pos = 0f64;
    let mut i = 0usize;
    while i < all.len() {
        let mut j = i;
        while j < all.len() && all[j].0 == all[i].0 {
            j += 1;
        }
        let avg_rank = (i + j + 1) as f64 / 2.0; // 1-based ranks
        for k in i..j {
            if all[k].1 {
                rank_sum_pos += avg_rank;
            }
        }
        i = j;
    }
    let n_pos = pos.len() as f64;
    let n_neg = neg.len() as f64;
    (rank_sum_pos - n_pos * (n_pos + 1.0) / 2.0) / (n_pos * n_neg)
}

pub fn evaluate(g: &Graph, seed: u64) -> LinkPredEval {
    let t0 = std::time::Instant::now();
    let n = g.n_nodes();
    let pairs = undirected_pairs(g);
    let n_pairs_total = pairs.len();
    let mut rng = Rng::new(seed);

    // Stratified holdout: shuffle within predicate, take 10%.
    // Wave96: BTreeMap — HashMap iteration order made the same
    // seed+input evaluate differently from call to call.
    let mut by_pred: std::collections::BTreeMap<u8, Vec<(u32, u32, u8)>> =
        std::collections::BTreeMap::new();
    for p in pairs {
        by_pred.entry(p.2).or_default().push(p);
    }
    let mut train: Vec<(u32, u32, u8)> = Vec::new();
    let mut held: Vec<(u32, u32)> = Vec::new();
    for (_pred, mut ps) in by_pred {
        rng.shuffle(&mut ps);
        let k = ((ps.len() as f64) * HOLDOUT_FRAC).round() as usize;
        for (i, (a, b, p)) in ps.into_iter().enumerate() {
            if i < k {
                held.push((a, b));
            } else {
                train.push((a, b, p));
            }
        }
    }
    let held_set: std::collections::HashSet<(u32, u32)> = held.iter().copied().collect();
    let adj = build_adj(n, &train);

    let (cands, skipped, truncated) = candidates(&adj, &mut rng);
    let cand_set: std::collections::HashSet<(u32, u32)> = cands.iter().copied().collect();
    let held_in_cand = held.iter().filter(|p| cand_set.contains(p)).count();

    // Exact coverage, independent of the candidate cap: a held-out pair
    // is recoverable by any 2-hop heuristic iff its endpoints share a
    // common neighbour in the train graph.
    let held_with_cn = held
        .iter()
        .filter(|&&(a, b)| {
            let (na, nb) = (&adj[a as usize], &adj[b as usize]);
            let (mut i, mut j) = (0usize, 0usize);
            while i < na.len() && j < nb.len() {
                match na[i].cmp(&nb[j]) {
                    std::cmp::Ordering::Equal => return true,
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                }
            }
            false
        })
        .count();

    // Score all candidates under the three models.
    let mut scored: Vec<(u32, u32, f64, f64, f64, usize)> = Vec::with_capacity(cands.len());
    for &(a, b) in &cands {
        let (cn, aa, ra, ncn) = scores(&adj, a as usize, b as usize);
        scored.push((a, b, cn, aa, ra, ncn));
    }

    // Negatives: sample 10x positives from candidates that are not held-out.
    let non_held: Vec<usize> = scored
        .iter()
        .enumerate()
        .filter(|(_, (a, b, _, _, _, _))| !held_set.contains(&(*a, *b)))
        .map(|(i, _)| i)
        .collect();
    let neg_idx = {
        let mut idx = non_held.clone();
        rng.shuffle(&mut idx);
        idx.truncate(held_in_cand * NEG_PER_POS);
        idx
    };
    let pos_scores = |col: fn(&(u32, u32, f64, f64, f64, usize)) -> f64| -> (Vec<f64>, Vec<f64>) {
        let pos: Vec<f64> = scored
            .iter()
            .filter(|(a, b, _, _, _, _)| held_set.contains(&(*a, *b)))
            .map(col)
            .collect();
        let neg: Vec<f64> = neg_idx.iter().map(|&i| col(&scored[i])).collect();
        (pos, neg)
    };

    let precision_at = |col: fn(&(u32, u32, f64, f64, f64, usize)) -> f64, k: usize| -> f64 {
        let mut idx: Vec<usize> = (0..scored.len()).collect();
        idx.sort_by(|&x, &y| {
            col(&scored[y])
                .partial_cmp(&col(&scored[x]))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(scored[x].0.cmp(&scored[y].0))
                .then(scored[x].1.cmp(&scored[y].1))
        });
        let k = k.min(idx.len());
        if k == 0 {
            return 0.0;
        }
        let hits = idx[..k]
            .iter()
            .filter(|&&i| held_set.contains(&(scored[i].0, scored[i].1)))
            .count();
        hits as f64 / k as f64
    };

    let models = ["common-neighbours", "adamic-adar", "resource-allocation"];
    let cols: [fn(&(u32, u32, f64, f64, f64, usize)) -> f64; 3] = [|s| s.2, |s| s.3, |s| s.4];
    let mut evals = Vec::new();
    for (mi, model) in models.iter().enumerate() {
        let (pos, neg) = pos_scores(cols[mi]);
        evals.push(ModelEval {
            model: model.to_string(),
            auc: auc(&pos, &neg),
            precision_at_100: precision_at(cols[mi], 100),
            precision_at_1000: precision_at(cols[mi], 1000),
            precision_at_10000: precision_at(cols[mi], 10000),
            n_positives_in_candidates: held_in_cand,
        });
    }

    LinkPredEval {
        n_pairs_total,
        n_train_pairs: train.len(),
        n_held_out: held.len(),
        n_candidates: cands.len(),
        n_candidates_skipped_hub: skipped,
        candidates_truncated: truncated,
        held_out_in_candidates: held_in_cand,
        coverage: if held.is_empty() {
            0.0
        } else {
            held_in_cand as f64 / held.len() as f64
        },
        held_out_with_common_neighbour: held_with_cn,
        coverage_exact: if held.is_empty() {
            0.0
        } else {
            held_with_cn as f64 / held.len() as f64
        },
        models: evals,
        seconds: t0.elapsed().as_secs_f64(),
    }
}

/// Full-graph predictions: top-N per model over 2-hop candidates.
pub fn predict(g: &Graph, seed: u64, date: &str, run_id: &str) -> Vec<PredictedLink> {
    let n = g.n_nodes();
    let pairs = undirected_pairs(g);
    let adj = build_adj(n, &pairs);
    let mut rng = Rng::new(seed);
    let (cands, _skipped, _trunc) = candidates(&adj, &mut rng);

    let mut scored: Vec<(u32, u32, f64, f64, f64, usize)> = Vec::with_capacity(cands.len());
    for &(a, b) in &cands {
        let (cn, aa, ra, ncn) = scores(&adj, a as usize, b as usize);
        scored.push((a, b, cn, aa, ra, ncn));
    }

    let models = ["common-neighbours", "adamic-adar", "resource-allocation"];
    let cols: [fn(&(u32, u32, f64, f64, f64, usize)) -> f64; 3] = [|s| s.2, |s| s.3, |s| s.4];
    let mut out: Vec<PredictedLink> = Vec::new();
    // Dedup across models: keep the best (model, score) per pair by AA rank
    // order — simplest: emit per-model top lists, dedup by pair keeping the
    // first (highest-priority model order: AA, RA, CN).
    let mut seen: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    for mi in [1usize, 2, 0] {
        let mut idx: Vec<usize> = (0..scored.len()).collect();
        idx.sort_by(|&x, &y| {
            cols[mi](&scored[y])
                .partial_cmp(&cols[mi](&scored[x]))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(scored[x].0.cmp(&scored[y].0))
                .then(scored[x].1.cmp(&scored[y].1))
        });
        let mut emitted = 0usize;
        for &i in &idx {
            if emitted >= TOP_PER_MODEL {
                break;
            }
            let (a, b, cn, aa, ra, ncn) = scored[i];
            if !seen.insert((a, b)) {
                continue;
            }
            let score = cols[mi](&scored[i]);
            let _ = (cn, aa, ra);
            let subj = &g.nodes[a as usize];
            let obj = &g.nodes[b as usize];
            out.push(PredictedLink {
                id: Graph::edge_stable_id(&subj.id, "PREDICTED_LINK", &obj.id),
                subject: subj.id.clone(),
                object: obj.id.clone(),
                subject_type: g.type_name(a as usize).to_string(),
                object_type: g.type_name(b as usize).to_string(),
                predicate: "PREDICTED_LINK".to_string(),
                score,
                model: models[mi].to_string(),
                common_neighbours: ncn,
                date: date.to_string(),
                run_id: run_id.to_string(),
            });
            emitted += 1;
        }
    }
    out
}
/// Wave96: real calendar date, YYYY-MM-DD exactly.
fn real_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    // Wave131: u32 parsing accepts a leading '+', so "+026-01-01"
    // passed as a canonical date; digits only.
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().ok();
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    if y == 0 || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let dim = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][(m - 1) as usize];
    d <= dim
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Unknown op answers not_found before parsing the payload (wave32).
    // Per-op allowlists (wave63): cross-op/unknown fields were ignored.
    let graph_fields = ["n", "edges", "node_types", "type_names", "node_ids"];
    let allowed: Vec<&str> = match op {
        "scores" => graph_fields.iter().copied().chain(["pairs"]).collect(),
        "candidates" => graph_fields
            .iter()
            .copied()
            .chain(["seed", "sample_cap"])
            .collect(),
        "evaluate" => graph_fields.iter().copied().chain(["seed"]).collect(),
        "predict" => graph_fields
            .iter()
            .copied()
            .chain(["seed", "date", "run_id"])
            .collect(),
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, &allowed, op)?;
    // Optionals validated before graph conversion/compute, so neither
    // masks the other (wave63; sample_cap was checked after candidate
    // generation).
    let seed = match input.get("seed") {
        None => 0x5EED,
        Some(v) if v.is_null() => return Err(err("seed: null not allowed")),
        Some(v) => integral_u64(v)
            .ok_or_else(|| err(format!("seed: u64 required, got {}", type_name(v))))?,
    };
    let sample_cap = match input.get("sample_cap") {
        None => 20usize,
        Some(v) if v.is_null() => return Err(err("sample_cap: null not allowed")),
        Some(v) => integral_u64(v)
            .filter(|c| *c <= 10_000)
            .ok_or_else(|| err("sample_cap must be integer 0..=10000"))?
            as usize,
    };
    let opt_str = |k: &str| -> Result<&str, OrganelleError> {
        match input.get(k) {
            None => Ok("unspecified"),
            Some(v) if v.is_null() => Err(err(format!("{k}: null not allowed"))),
            Some(v) => v.as_str().filter(|s| s.len() <= 64).ok_or_else(|| {
                err(format!(
                    "{k}: string <=64 bytes required, got {}",
                    type_name(v)
                ))
            }),
        }
    };
    let date = opt_str("date")?;
    let run_id = opt_str("run_id")?;
    // Wave96: impossible/padded dates and invisible run_ids were
    // echoed into predictions. Absent defaults stay "unspecified".
    if input.get("date").is_some() && !real_date(date) {
        return Err(err("date must be a real YYYY-MM-DD calendar date"));
    }
    if input.get("run_id").is_some() && !canonical_id(run_id) {
        return Err(err("run_id must be a canonical id"));
    }
    let g = graph_from_input(input)?;
    match op {
        "scores" => {
            let pairs = undirected_pairs(&g);
            let adj = build_adj(g.n_nodes(), &pairs);
            let mut out = Vec::new();
            let pairs_v = req_field(input, "pairs")?;
            let pair_arr = pairs_v
                .as_array()
                .ok_or_else(|| err(format!("pairs: array required, got {}", type_name(pairs_v))))?;
            if pair_arr.len() > 10_000 {
                return Err(err("pairs out of range"));
            }
            let mut seen_pairs = std::collections::HashSet::new();
            for (pi, p) in pair_arr.iter().enumerate() {
                let a = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                    err(format!("pairs[{pi}]: [a,b] required, got {}", type_name(p)))
                })?;
                for (j, x) in a.iter().enumerate() {
                    if integral_u64(x).is_none() {
                        return Err(err(format!(
                            "pairs[{pi}][{j}]: integer required, got {}",
                            type_name(x)
                        )));
                    }
                }
                let (x, y) = (integral_u64(&a[0]), integral_u64(&a[1]));
                match (x, y) {
                    (Some(x), Some(y))
                        if x != y && (x as usize) < g.n_nodes() && (y as usize) < g.n_nodes() =>
                    {
                        // Duplicate pairs (either order) duplicated rows.
                        let key = if x < y { (x, y) } else { (y, x) };
                        if !seen_pairs.insert(key) {
                            return Err(err("pairs must not contain duplicates"));
                        }
                        let (cn, aa, ra, ncn) = scores(&adj, x as usize, y as usize);
                        out.push(serde_json::json!({"a": x, "b": y, "cn": cn,
                            "adamic_adar": aa, "resource_allocation": ra, "common_neighbours": ncn,
                            "adjacent": is_adjacent(&adj, x as usize, y as usize)}));
                    }
                    _ => return Err(err("pair out of range")),
                }
            }
            Ok(serde_json::json!({"scores": out}))
        }
        "candidates" => {
            let pairs = undirected_pairs(&g);
            let adj = build_adj(g.n_nodes(), &pairs);
            let mut rng = Rng::new(seed);
            let (mut cands, skipped, truncated) = candidates(&adj, &mut rng);
            cands.sort_unstable();
            let sample: Vec<Value> = cands
                .iter()
                .take(sample_cap)
                .map(|&(a, b)| serde_json::json!([a, b]))
                .collect();
            Ok(serde_json::json!({"n_candidates": cands.len(),
                "n_skipped_hub": skipped, "truncated": truncated, "sample": sample}))
        }
        "evaluate" => {
            let ev = evaluate(&g, seed);
            // No held-out positives at all: evaluation is meaningless and
            // AUC serialized as JSON null; reject (wave32). Held-out
            // positives that never reach candidates keep the historical
            // result, with auc_defined=false labelling the null AUC.
            if ev.n_held_out == 0 {
                return Err(err("evaluate undefined: no held-out positives"));
            }
            let auc_defined = ev.models.iter().all(|m| m.auc.is_finite());
            let mut v = serde_json::to_value(&ev).unwrap();
            if let Some(o) = v.as_object_mut() {
                o.insert("auc_defined".to_string(), serde_json::json!(auc_defined));
            }
            v.as_object_mut().map(|o| o.remove("seconds"));
            Ok(v)
        }
        "predict" => {
            let preds = predict(&g, seed, date, run_id);
            Ok(
                serde_json::json!({"predictions": serde_json::to_value(&preds).unwrap(),
                "n_predictions": preds.len()}),
            )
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
        name: "linkpred".to_string(),
        codon: "lp".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference 2-hop link prediction organelle (inventory A10, A11)".to_string(),
        contracts: vec![
            Contract {
                op: "scores".to_string(),
                description: "A10 CN/Adamic-Adar/resource-allocation for explicit pairs"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges","pairs"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"type_names":{"type":"array","maxItems":256,"items":{"type":"string","minLength":1,"maxLength":256}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":256}},"pairs":{"type":"array","maxItems":10000,"description":"handler-enforced: unique [a,b] pairs, a!=b, endpoints < n","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "candidates".to_string(),
                description: "A11 hub-capped 2-hop candidate generation; seed/sample_cap optional"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"type_names":{"type":"array","maxItems":256,"items":{"type":"string","minLength":1,"maxLength":256}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":256}},"seed":{"type":"integer","minimum":0},"sample_cap":{"type":"integer","minimum":0,"maximum":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "evaluate".to_string(),
                description:
                    "Stratified 10% holdout eval: AUC + precision@k per model; seed optional"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"type_names":{"type":"array","maxItems":256,"items":{"type":"string","minLength":1,"maxLength":256}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":256}},"seed":{"type":"integer","minimum":0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "predict".to_string(),
                description:
                    "Top-200 per model PREDICTED_LINK hypotheses; seed/date/run_id optional"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"type_names":{"type":"array","maxItems":256,"items":{"type":"string","minLength":1,"maxLength":256}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":256}},"seed":{"type":"integer","minimum":0},"date":{"type":"string","maxLength":10,"pattern":"^[0-9]{4}-[0-9]{2}-[0-9]{2}$","description":"handler-enforced: real calendar date"},"run_id":{"type":"string","minLength":1,"maxLength":64,"description":"handler-enforced: canonical id, no invisible/format chars"}}}),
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
