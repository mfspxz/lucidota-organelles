//! ref-leiden (codon `ld`) — A03 Leiden, verbatim from pattern-analysis-10x/waves/w1/src/leiden.rs:1-399 + rng.rs; Graph shim input-shape only. ReadOnly, Proven.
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
        // Wave131: total accessors — out-of-range node panicked.
        self.und_simple.get(v).map(|a| a.len()).unwrap_or(0)
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.nodes
            .get(v)
            .and_then(|node| self.type_names.get(node.type_id as usize))
            .map(|s| s.as_str())
            .unwrap_or("?")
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
            // Wave96: total id text budget checked before cloning
            // (256B x 1e6 ids admitted ~256MB), and ids must be unique
            // canonical identities (duplicates/lookalikes made rows
            // indistinguishable).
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
// Leiden community detection (Traag, Waltman & van Eck 2019), implemented in
// Rust over the undirected simple graph. Quality function is the
// Reichardt–Bornholdt (RB) configuration model — resolution-modularity,
// the `leidenalg` default (`RBConfigurationVertexPartition`):
//   Q_γ = Σ_c [ L_c/m − γ·(d_c/2m)² ]
// where L_c is the internal edge weight of community c, d_c its degree
// sum, and m the total edge weight. At γ=1 this is Newman–Girvan
// modularity. (CPM was rejected: at γ=1 it gives zero gain for merging
// two connected singletons, so no community ever forms.)
//
// Move gain for a node v of degree k_v from community A to B (quality
// scaled by m, self-loops cancel in the edge terms):
//   Δ = k_v,B − k_v,A − γ·k_v/(2m)·(d_B − d_A + k_v)
// Singleton move:
//   Δ = −k_v,A + γ·k_v·(d_A − k_v)/(2m)
// Aggregate nodes carry their degree (external weights + 2× self-loop
// weight) and self-loop weight, so the formulas hold at every level.
//
// Phases per level: local move (greedy best move, seeded-shuffle order) →
// refinement (singleton-start local move on each community's induced
// subgraph, which keeps refined communities connected) → aggregation.
// Deterministic: all randomness comes from the seeded RNG; ties break by
// lowest community id.

pub struct LeidenResult {
    /// Community id per original node (dense, sorted by descending size).
    pub membership: Vec<u32>,
    /// Community sizes, descending.
    pub sizes: Vec<usize>,
    /// Newman–Girvan modularity of the final partition on the original graph.
    pub modularity: f64,
    /// RB quality at the run's γ (raw, m-scaled: Σ_c [L_c − γ·d_c²/4m]).
    pub rb_quality: f64,
    pub gamma: f64,
    pub n_levels: usize,
    pub seconds: f64,
}

/// Weighted level graph (level 0 = original undirected graph, weight 1).
/// `adj` stores external edges only; self-loop weight lives in `loop_w`
/// and is counted twice in `degree`.
struct LevelGraph {
    adj: Vec<Vec<(u32, f64)>>,
    degree: Vec<f64>,
    loop_w: Vec<f64>,
    /// Total edge weight m (each undirected edge once, self-loops incl.).
    total_m: f64,
}

impl LevelGraph {
    fn n(&self) -> usize {
        self.adj.len()
    }
}

/// Remap membership to dense ids 0..k, preserving first-seen order.
fn densify(membership: &mut Vec<u32>) -> usize {
    let mut map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut next = 0u32;
    for m in membership.iter_mut() {
        let e = map.entry(*m).or_insert_with(|| {
            let id = next;
            next += 1;
            id
        });
        *m = *e;
    }
    next as usize
}

/// Greedy local-move phase on `g`, mutating `membership` in place.
/// Returns the number of moves made. Sweeps until a full sweep moves
/// nothing (cap 100 sweeps).
fn local_move(g: &LevelGraph, membership: &mut Vec<u32>, gamma: f64, rng: &mut Rng) -> usize {
    let n = g.n();
    let two_m = 2.0 * g.total_m;
    let k = densify(membership);
    let mut comm_deg = vec![0f64; k];
    for (v, &c) in membership.iter().enumerate() {
        comm_deg[c as usize] += g.degree[v];
    }
    let mut order: Vec<usize> = (0..n).collect();
    let mut total_moves = 0usize;
    let mut nb: Vec<(u32, f64)> = Vec::new();

    for _sweep in 0..100 {
        rng.shuffle(&mut order);
        let mut moves = 0usize;
        for &v in &order {
            let a = membership[v] as usize;
            let kv = g.degree[v];
            if kv == 0.0 {
                continue; // Isolated node: no improving move exists.
            }
            nb.clear();
            for &(u, w) in &g.adj[v] {
                nb.push((membership[u as usize], w));
            }
            if nb.is_empty() {
                continue;
            }
            nb.sort_unstable_by_key(|&(c, _)| c);
            // First pass: k_v,A (own community).
            let mut k_va = 0.0f64;
            for &(c, w) in &nb {
                if c as usize == a {
                    k_va += w;
                }
            }
            let d_a = comm_deg[a];
            let mut best_comm = a;
            let mut best_gain = 0.0f64; // staying put
            let mut i = 0usize;
            while i < nb.len() {
                let c = nb[i].0 as usize;
                let mut kw = 0.0f64;
                while i < nb.len() && nb[i].0 as usize == c {
                    kw += nb[i].1;
                    i += 1;
                }
                if c == a {
                    continue;
                }
                let gain = kw - k_va - gamma * kv / two_m * (comm_deg[c] - d_a + kv);
                if gain > best_gain + 1e-10 {
                    best_gain = gain;
                    best_comm = c;
                }
            }
            // Singleton move.
            let gain_single = -k_va + gamma * kv * (d_a - kv) / two_m;
            if gain_single > best_gain + 1e-10 {
                best_gain = gain_single;
                best_comm = usize::MAX; // marker: new singleton community
            }
            if best_comm != a && best_gain > 1e-10 {
                comm_deg[a] -= kv;
                if best_comm == usize::MAX {
                    let new_id = comm_deg.len();
                    comm_deg.push(kv);
                    membership[v] = new_id as u32;
                } else {
                    comm_deg[best_comm] += kv;
                    membership[v] = best_comm as u32;
                }
                moves += 1;
            }
        }
        total_moves += moves;
        if moves == 0 {
            break;
        }
    }
    densify(membership);
    total_moves
}

/// Refinement: for each community, run local move from singletons on the
/// induced subgraph (with the subgraph's own total weight, as in
/// leidenalg). Returns a sub-partition of `membership` (dense ids).
fn refine(g: &LevelGraph, membership: &[u32], gamma: f64, rng: &mut Rng) -> Vec<u32> {
    let n = g.n();
    let mut by_comm: std::collections::BTreeMap<u32, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (v, &c) in membership.iter().enumerate() {
        by_comm.entry(c).or_default().push(v);
    }
    let mut refined = vec![0u32; n];
    let mut next_id = 0u32;
    for (_c, members) in by_comm {
        if members.len() == 1 {
            refined[members[0]] = next_id;
            next_id += 1;
            continue;
        }
        let mut local_idx: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for (li, &v) in members.iter().enumerate() {
            local_idx.insert(v, li);
        }
        let m = members.len();
        let mut adj: Vec<Vec<(u32, f64)>> = vec![Vec::new(); m];
        let mut degree: Vec<f64> = vec![0.0; m];
        let mut loop_w: Vec<f64> = vec![0.0; m];
        let mut total_m = 0.0f64;
        for (li, &v) in members.iter().enumerate() {
            loop_w[li] = g.loop_w[v];
            total_m += g.loop_w[v];
            let mut deg = 2.0 * g.loop_w[v];
            for &(u, w) in &g.adj[v] {
                if let Some(&lu) = local_idx.get(&(u as usize)) {
                    adj[li].push((lu as u32, w));
                    deg += w;
                    if (u as usize) > v {
                        total_m += w;
                    }
                }
            }
            degree[li] = deg;
        }
        let sub = LevelGraph {
            adj,
            degree,
            loop_w,
            total_m,
        };
        let mut sub_membership: Vec<u32> = (0..m as u32).collect();
        local_move(&sub, &mut sub_membership, gamma, rng);
        let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for (li, &v) in members.iter().enumerate() {
            let sc = sub_membership[li];
            let gid = *remap.entry(sc).or_insert_with(|| {
                let id = next_id;
                next_id += 1;
                id
            });
            refined[v] = gid;
        }
    }
    refined
}

/// Aggregate `g` by partition `part` (dense ids). Internal edges become
/// self-loop weight; degrees are preserved by summation; total_m is
/// unchanged.
fn aggregate(g: &LevelGraph, part: &[u32], n_parts: usize) -> LevelGraph {
    let mut degree = vec![0f64; n_parts];
    let mut loop_w = vec![0f64; n_parts];
    for (v, &p) in part.iter().enumerate() {
        degree[p as usize] += g.degree[v];
        loop_w[p as usize] += g.loop_w[v];
    }
    let mut cross: Vec<(u32, u32, f64)> = Vec::new();
    for (v, nbrs) in g.adj.iter().enumerate() {
        let pv = part[v];
        for &(u, w) in nbrs {
            let pu = part[u as usize];
            if pv == pu {
                if (u as usize) > v {
                    loop_w[pv as usize] += w;
                }
            } else if pv < pu {
                cross.push((pv, pu, w));
            }
        }
    }
    cross.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut adj: Vec<Vec<(u32, f64)>> = vec![Vec::new(); n_parts];
    let mut i = 0usize;
    while i < cross.len() {
        let (a, b, _) = cross[i];
        let mut w = 0.0f64;
        while i < cross.len() && cross[i].0 == a && cross[i].1 == b {
            w += cross[i].2;
            i += 1;
        }
        adj[a as usize].push((b, w));
        adj[b as usize].push((a, w));
    }
    LevelGraph {
        adj,
        degree,
        loop_w,
        total_m: g.total_m,
    }
}

/// Partitions equal as groupings? Compare via community representative
/// (minimum member) per node.
fn same_partition(a: &[u32], b: &[u32]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let rep = |m: &[u32]| -> Vec<u32> {
        let mut min_member: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for (v, &c) in m.iter().enumerate() {
            let e = min_member.entry(c).or_insert(v as u32);
            if (v as u32) < *e {
                *e = v as u32;
            }
        }
        m.iter().map(|&c| min_member[&c]).collect::<Vec<u32>>()
    };
    rep(a) == rep(b)
}

pub fn leiden(g: &Graph, gamma: f64, seed: u64) -> LeidenResult {
    // Non-finite/negative resolution has no RB meaning; fall back to the
    // documented default instead of emitting NaN quality (wave32).
    let gamma = if gamma.is_finite() && gamma >= 0.0 {
        gamma
    } else {
        1.0
    };
    let t0 = std::time::Instant::now();
    let n = g.n_nodes();
    // Inconsistent public Graph (adjacency length mismatch or neighbour
    // out of range) panicked in local_move; fall back to singletons
    // (wave63, as quality() wave32).
    if g.und_simple.len() != n || g.und_simple.iter().flatten().any(|&u| (u as usize) >= n) {
        return LeidenResult {
            membership: (0..n as u32).collect(),
            sizes: vec![1; n],
            modularity: 0.0,
            rb_quality: 0.0,
            gamma,
            n_levels: 0,
            seconds: t0.elapsed().as_secs_f64(),
        };
    }
    let mut rng = Rng::new(seed);

    let total_m = g.und_simple.iter().map(|v| v.len()).sum::<usize>() as f64 / 2.0;
    let mut level = LevelGraph {
        adj: g
            .und_simple
            .iter()
            .map(|nbrs| nbrs.iter().map(|&u| (u, 1.0f64)).collect())
            .collect(),
        degree: g.und_simple.iter().map(|v| v.len() as f64).collect(),
        loop_w: vec![0.0; n],
        total_m,
    };
    let mut members: Vec<Vec<u32>> = (0..n as u32).map(|v| vec![v]).collect();
    let mut membership: Vec<u32> = (0..n as u32).collect();
    let mut n_levels = 0usize;

    for _level in 0..50 {
        n_levels += 1;
        let moves = local_move(&level, &mut membership, gamma, &mut rng);
        let refined = refine(&level, &membership, gamma, &mut rng);
        let n_refined = {
            let mut s: std::collections::HashSet<u32> = std::collections::HashSet::new();
            for &r in &refined {
                s.insert(r);
            }
            s.len()
        };
        let refine_changed = !same_partition(&refined, &membership);
        if (moves == 0 && !refine_changed) || n_refined == level.n() {
            break;
        }
        let new_level = aggregate(&level, &refined, n_refined);
        let mut new_membership = vec![0u32; n_refined];
        let mut new_members: Vec<Vec<u32>> = vec![Vec::new(); n_refined];
        for (v, &p) in refined.iter().enumerate() {
            new_membership[p as usize] = membership[v];
            new_members[p as usize].extend_from_slice(&members[v]);
        }
        level = new_level;
        members = new_members;
        membership = new_membership;
    }

    let mut final_membership = vec![0u32; n];
    for (lnode, &c) in membership.iter().enumerate() {
        for &orig in &members[lnode] {
            final_membership[orig as usize] = c;
        }
    }
    let mut sizes_map: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for &c in &final_membership {
        *sizes_map.entry(c).or_insert(0) += 1;
    }
    let mut order: Vec<(u32, usize)> = sizes_map.into_iter().collect();
    order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut sizes: Vec<usize> = Vec::new();
    for (new_id, (old, sz)) in order.iter().enumerate() {
        remap.insert(*old, new_id as u32);
        sizes.push(*sz);
    }
    for m in final_membership.iter_mut() {
        *m = remap[m];
    }

    let (modularity, rb_quality) = quality(g, &final_membership, gamma);
    LeidenResult {
        membership: final_membership,
        sizes,
        modularity,
        rb_quality,
        gamma,
        n_levels,
        seconds: t0.elapsed().as_secs_f64(),
    }
}

/// Newman–Girvan modularity + m-scaled RB quality of a partition on the
/// original undirected simple graph.
pub fn quality(g: &Graph, membership: &[u32], gamma: f64) -> (f64, f64) {
    // Wave131: same gamma sanitization as leiden() — non-finite or
    // negative resolution emitted NaN rb_quality here.
    let gamma = if gamma.is_finite() && gamma >= 0.0 {
        gamma
    } else {
        1.0
    };
    // Inconsistent graph/membership (public struct fields) must not panic.
    if membership.len() != g.und_simple.len()
        || g.und_simple
            .iter()
            .flatten()
            .any(|&u| (u as usize) >= membership.len())
    {
        return (0.0, 0.0);
    }
    let m2 = g.und_simple.iter().map(|v| v.len()).sum::<usize>() as f64; // 2m
    let m = m2 / 2.0;
    if m == 0.0 {
        return (0.0, 0.0);
    }
    let mut internal: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
    let mut deg_sum: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
    for (v, nbrs) in g.und_simple.iter().enumerate() {
        let c = membership[v];
        *deg_sum.entry(c).or_insert(0.0) += nbrs.len() as f64;
        for &u in nbrs {
            if membership[u as usize] == c && (u as usize) > v {
                *internal.entry(c).or_insert(0.0) += 1.0;
            }
        }
    }
    let mut q = 0.0f64;
    let mut rb = 0.0f64;
    for (c, dc) in &deg_sum {
        let lc = internal.get(c).copied().unwrap_or(0.0);
        q += lc / m - (dc / m2) * (dc / m2);
        rb += lc - gamma * dc * dc / (4.0 * m);
    }
    (q, rb)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "leiden" => {
            // Unknown fields were ignored (typo'd gama/sed fell back to
            // defaults); optionals are validated before graph conversion
            // so neither masks the other (wave63).
            check_fields(
                input,
                &[
                    "n",
                    "edges",
                    "node_types",
                    "type_names",
                    "node_ids",
                    "gamma",
                    "seed",
                ],
                "leiden",
            )?;
            let gamma = match input.get("gamma") {
                None => 1.0,
                Some(v) if v.is_null() => return Err(err("gamma: null not allowed")),
                Some(v) => v
                    .as_f64()
                    .filter(|x| x.is_finite() && (0.0..=1000.0).contains(x))
                    // Normalize -0.0 so it is not echoed back.
                    .map(|x| x + 0.0)
                    .ok_or_else(|| err("gamma must be finite 0..=1000"))?,
            };
            let seed = match input.get("seed") {
                None => 0x5EED,
                Some(v) if v.is_null() => return Err(err("seed: null not allowed")),
                Some(v) => integral_u64(v)
                    .ok_or_else(|| err(format!("seed: u64 required, got {}", type_name(v))))?,
            };
            let g = graph_from_input(input)?;
            let r = leiden(&g, gamma, seed);
            Ok(
                serde_json::json!({"membership": r.membership, "sizes": r.sizes,
                "modularity": r.modularity, "rb_quality": r.rb_quality,
                "gamma": r.gamma, "n_levels": r.n_levels}),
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
        name: "leiden".to_string(),
        codon: "ld".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Leiden community detection organelle (inventory A03)".to_string(),
        contracts: vec![Contract {
            op: "leiden".to_string(),
            description: "Leiden RB-configuration communities, undirected; gamma/seed optional"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"type_names":{"type":"array","maxItems":256,"items":{"type":"string","minLength":1,"maxLength":256}},"node_ids":{"type":"array","maxItems":1000000,"description":"handler-enforced: unique canonical ids, total text <=8MiB","items":{"type":"string","minLength":1,"maxLength":256}},"gamma":{"type":"number","minimum":0,"maximum":1000,"description":"optional, default 1"},"seed":{"type":"integer","minimum":0,"description":"optional, default 24301"}}}),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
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
