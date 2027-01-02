//! ref-motifs (codon `mo`) — A13 motif counting, verbatim pattern-analysis-10x/waves/w1/src/motifs.rs:26-309,310-317,347-419 + vf2.rs:17-290; Graph shim only. load_timestamps (file IO) replaced by supplied timestamps input. ReadOnly, Proven.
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
/// Wave154: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave154: name the actual JSON shape; missing vs null vs mistyped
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
        // wave86: out-of-range direct-API access panicked.
        self.und_simple.get(v).map_or(0, |a| a.len())
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.nodes
            .get(v)
            .and_then(|n| self.type_names.get(n.type_id as usize))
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
/// Bounded caller-string echo for errors (wave86: unbounded echo).
fn bounded(s: &str) -> String {
    echo(s)
}
fn clean_id(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", bounded(k))));
        }
    }
    Ok(())
}
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    let n_v = field(input, "n")?;
    let n = n_v
        .as_u64()
        .ok_or_else(|| err(format!("n must be an integer, got {}", shape(n_v))))?
        as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let edges_v = field(input, "edges")?;
    let edge_arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
    if edge_arr.len() > 1_000_000 {
        return Err(err("edges too long"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for e in edge_arr {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| err("edge must be [a,b] or [a,b,pred]"))?;
        let (x, y) = (a[0].as_u64(), a[1].as_u64());
        let p = if a.len() == 3 {
            a[2].as_u64()
                .filter(|p| *p <= 255)
                .ok_or_else(|| err("edge pred must be an integer in [0,255]"))? as u8
        } else {
            0
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x == y {
                    return Err(err("self-loop edge rejected"));
                }
                edges.push((x as u32, y as u32, p));
            }
            _ => return Err(err("edge out of range")),
        }
    }
    edges.sort_unstable();
    edges.dedup();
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
                .map(|v| {
                    v.as_u64()
                        .filter(|t| *t <= 255)
                        .map(|t| t as u8)
                        .ok_or_else(|| err("node_types entries must be integers in [0,255]"))
                })
                .collect::<Result<Vec<u8>, OrganelleError>>()?
        }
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
            let mut total_id_chars = 0usize;
            let mut ids = Vec::with_capacity(n);
            for v in a {
                let id = v
                    .as_str()
                    .filter(|s| clean_id(s))
                    .ok_or_else(|| {
                        err("node_ids entries must be non-blank unpadded strings <=4096 bytes, no invisible/control chars")
                    })?;
                // wave86: total identity-char budget (n x 4096 was unbounded).
                total_id_chars += id.chars().count();
                if total_id_chars > 1_000_000 {
                    return Err(err("node_ids total chars over budget (max 1000000)"));
                }
                if !seen.insert(id.to_string()) {
                    return Err(err("node_ids must be unique"));
                }
                ids.push(id.to_string());
            }
            ids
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
    let type_names: Vec<String> = match input.get("type_names") {
        None => vec!["?".to_string()],
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("type_names must be an array, got {}", shape(v))))?;
            if a.is_empty() || a.len() > 256 {
                return Err(err("type_names must have 1..=256 entries"));
            }
            let names = a
                .iter()
                .map(|v| {
                    v.as_str()
                        .filter(|s| clean_id(s))
                        .map(String::from)
                        .ok_or_else(|| err("type_names entries must be non-blank unpadded strings, no invisible/control chars"))
                })
                .collect::<Result<Vec<String>, OrganelleError>>()?;
            if names.iter().map(|s| s.chars().count()).sum::<usize>() > 1_000_000 {
                return Err(err("type_names total chars over budget (max 1000000)"));
            }
            let mut seen = std::collections::HashSet::new();
            if names.iter().any(|n| !seen.insert(n.clone())) {
                return Err(err("type_names must be unique"));
            }
            names
        }
    };
    if input.get("type_names").is_some() && types.iter().any(|&t| t as usize >= type_names.len()) {
        return Err(err("node_types entry beyond type_names"));
    }
    // Wave154: nonzero node_types without type_names silently merged
    // every type into "?" and type-named motifs counted zero.
    if input.get("type_names").is_none() && types.iter().any(|&t| t != 0) {
        return Err(err(
            "node_types nonzero entries require type_names to name them",
        ));
    }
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
#[allow(dead_code)]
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
use std::collections::HashMap;
#[derive(Debug, Clone)]
pub struct PatternNode {
    /// Allowed node type ids (None = any type).
    pub types: Option<Vec<u8>>,
    /// Minimum undirected degree (None = no constraint).
    pub min_degree: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub nodes: Vec<PatternNode>,
    /// Undirected pattern edges (a, b, predicate constraint or None).
    pub edges: Vec<(usize, usize, Option<u8>)>,
    /// Pairs that must NOT be adjacent in the target.
    pub non_edges: Vec<(usize, usize)>,
    /// If true, mapped target indices must strictly increase with pattern
    /// node order (automorphism suppression for symmetric patterns).
    pub monotone: bool,
}

impl Pattern {
    pub fn neighbours(&self, p: usize) -> Vec<(usize, Option<u8>)> {
        let mut out = Vec::new();
        for &(a, b, pred) in &self.edges {
            if a == p {
                out.push((b, pred));
            } else if b == p {
                out.push((a, pred));
            }
        }
        out
    }
    pub fn non_neighbours(&self, p: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for &(a, b) in &self.non_edges {
            if a == p {
                out.push(b);
            } else if b == p {
                out.push(a);
            }
        }
        out
    }
}

pub struct MatchResult {
    /// Matches found (capped at `cap`).
    pub count: usize,
    /// True when enumeration hit the cap (count is a lower bound).
    pub truncated: bool,
    /// Sample instances (target node indices per pattern node), up to
    /// `sample_cap`.
    pub samples: Vec<Vec<u32>>,
}

/// Count/enumerate matches of `pattern` in `g`, up to `cap` matches.
pub fn vf2_match(g: &Graph, pattern: &Pattern, cap: usize, sample_cap: usize) -> MatchResult {
    let pn = pattern.nodes.len();
    // wave86: cap=0 counted one match before noticing; pattern edges naming
    // nonexistent pattern nodes panicked in neighbours()/mapping indexing.
    if cap == 0 {
        return MatchResult {
            count: 0,
            truncated: true,
            samples: Vec::new(),
        };
    }
    // Wave119: self-edges/self-non-edges were silently ignored
    // (node unmapped at feasibility check); they match nothing.
    if pattern
        .edges
        .iter()
        .any(|&(a, b, _)| a >= pn || b >= pn || a == b)
        || pattern
            .non_edges
            .iter()
            .any(|&(a, b)| a >= pn || b >= pn || a == b)
    {
        return MatchResult {
            count: 0,
            truncated: false,
            samples: Vec::new(),
        };
    }
    // Static visit order: degree desc, then #constraints desc, then id.
    let mut order: Vec<usize> = (0..pn).collect();
    order.sort_by(|&a, &b| {
        let da = pattern.neighbours(a).len();
        let db = pattern.neighbours(b).len();
        db.cmp(&da)
            .then(
                pattern.nodes[b]
                    .types
                    .is_some()
                    .cmp(&pattern.nodes[a].types.is_some()),
            )
            .then(a.cmp(&b))
    });
    // Position of each pattern node in the visit order.
    let mut pos_in_order = vec![0usize; pn];
    for (i, &p) in order.iter().enumerate() {
        pos_in_order[p] = i;
    }

    // Precompute candidate target nodes per pattern node (type + degree
    // pruning). Sorted ascending for deterministic enumeration.
    let mut candidates: Vec<Vec<u32>> = Vec::with_capacity(pn);
    for p in 0..pn {
        let pn_node = &pattern.nodes[p];
        let mut cands = Vec::new();
        for v in 0..g.n_nodes() {
            if let Some(types) = &pn_node.types {
                if !types.contains(&g.nodes[v].type_id) {
                    continue;
                }
            }
            if let Some(md) = pn_node.min_degree {
                if g.und_degree(v) < md {
                    continue;
                }
            }
            cands.push(v as u32);
        }
        candidates.push(cands);
    }

    let mut mapping: Vec<Option<u32>> = vec![None; pn];
    let mut used: Vec<bool> = vec![false; g.n_nodes()];
    let mut count = 0usize;
    let mut truncated = false;
    let mut samples: Vec<Vec<u32>> = Vec::new();

    // Iterative DFS over the visit order. Stack frames are (depth,
    // next candidate index). A frame with next_ci > 0 is a resume frame:
    // on pop it first clears the previous candidate mapped for its
    // pattern node, then tries the next one. A depth == pn frame records
    // a complete match.
    //
    // Candidate generation (the performance-critical part): for a pattern
    // node with mapped neighbours, candidates are restricted to the
    // INTERSECTION of the target neighbours of those mapped neighbours —
    // the standard VF2 frontier. Without this the matcher is O(n^2) per
    // level (measured: triangle enumeration never finished). Only the
    // first node (no mapped neighbours) scans the precomputed list.
    let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
    // Per-frame candidate lists, recomputed when a frame is first visited
    // (resume frames reuse the list stored at their depth).
    let mut frame_cands: Vec<Vec<u32>> = vec![Vec::new(); pn];
    while let Some((depth, next_ci)) = stack.pop() {
        if depth == pn {
            count += 1;
            if count > cap {
                // One match beyond the cap: count is a lower bound.
                // Exactly cap matches is exact, not truncated.
                count = cap;
                truncated = true;
                break;
            }
            if samples.len() < sample_cap {
                samples.push(mapping.iter().map(|m| m.unwrap()).collect());
            }
            continue;
        }
        let p = order[depth];
        if next_ci > 0 {
            // Resuming: clear the previous candidate for p.
            if let Some(t) = mapping[p].take() {
                used[t as usize] = false;
            }
        } else {
            // First visit to this frame: build the restricted candidate
            // list from the mapped frontier.
            frame_cands[depth] = restricted_candidates(g, pattern, &mapping, &candidates[p], p);
        }
        let cands = &frame_cands[depth];
        // Monotone lower/upper bounds from already-mapped neighbours in
        // pattern-id order (mapping[p-1] < mapping[p] < mapping[p+1]).
        // Whichever of a consecutive pair is mapped later enforces the
        // constraint, so the full chain holds at every complete match.
        let mut lo: u32 = 0;
        let mut hi: u32 = u32::MAX;
        if pattern.monotone {
            if p > 0 {
                if let Some(m) = mapping[p - 1] {
                    lo = m + 1;
                }
            }
            if p + 1 < pn {
                if let Some(m) = mapping[p + 1] {
                    hi = m; // candidate must be < m
                }
            }
        }
        for (ci, &t) in cands.iter().enumerate().skip(next_ci) {
            if t < lo || t >= hi {
                continue;
            }
            if used[t as usize] {
                continue;
            }
            if !feasible(g, pattern, &mapping, p, t) {
                continue;
            }
            // Push resume frame, then descend.
            stack.push((depth, ci + 1));
            mapping[p] = Some(t);
            used[t as usize] = true;
            stack.push((depth + 1, 0));
            break;
        }
        // If no candidate was feasible, this depth is exhausted: nothing
        // to unmap here — the next pop is the parent resume frame, which
        // clears its own node before trying its next candidate.
    }

    MatchResult {
        count,
        truncated,
        samples,
    }
}

/// Candidates for pattern node `p` restricted to the intersection of the
/// target neighbours of p's already-mapped pattern neighbours, filtered by
/// the type/degree-pruned base list. Falls back to the base list when p
/// has no mapped neighbours (first node / disconnected patterns).
fn restricted_candidates(
    g: &Graph,
    pattern: &Pattern,
    mapping: &[Option<u32>],
    base_cands: &[u32],
    p: usize,
) -> Vec<u32> {
    let mut mapped_nbrs: Vec<u32> = Vec::new();
    for (q, _pred) in pattern.neighbours(p) {
        if let Some(mq) = mapping[q] {
            mapped_nbrs.push(mq);
        }
    }
    if mapped_nbrs.is_empty() {
        return base_cands.to_vec();
    }
    // Intersect sorted neighbour lists (und_simple is sorted).
    let mut result: Vec<u32> = g.und_simple[mapped_nbrs[0] as usize].clone();
    for &mq in &mapped_nbrs[1..] {
        result = intersect_sorted(&result, &g.und_simple[mq as usize]);
        if result.is_empty() {
            return result;
        }
    }
    // Type/degree filter via the sorted base list.
    result.retain(|t| base_cands.binary_search(t).is_ok());
    result
}

fn intersect_sorted(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    out
}

/// Feasibility of mapping pattern node `p` to target `t`, given the current
/// partial mapping: adjacency (with predicate) to mapped neighbours,
/// anti-edges to mapped non-neighbours.
fn feasible(g: &Graph, pattern: &Pattern, mapping: &[Option<u32>], p: usize, t: u32) -> bool {
    let t_adj = &g.und_typed[t as usize];
    let t_simple = &g.und_simple[t as usize];
    // Neighbours already mapped must be adjacent (predicate-respecting).
    for (q, pred) in pattern.neighbours(p) {
        if let Some(mq) = mapping[q] {
            let ok = match pred {
                Some(pr) => t_adj.iter().any(|&(u, p2)| u == mq && p2 == pr),
                None => t_simple.binary_search(&mq).is_ok(),
            };
            if !ok {
                return false;
            }
        }
    }
    // Non-neighbours already mapped must NOT be adjacent.
    for q in pattern.non_neighbours(p) {
        if let Some(mq) = mapping[q] {
            if t_simple.binary_search(&mq).is_ok() {
                return false;
            }
        }
    }
    true
}
pub const MOTIF_CAP: usize = 2_000_000;
pub const MOTIF_SAMPLE_CAP: usize = 200;
pub const HUB_MIN_DEGREE: usize = 100;
pub const TIME_WINDOW_SECS: i64 = 86_400;

#[derive(Debug, Clone, Serialize)]
pub struct MotifReceipt {
    pub motif: String,
    pub version: String,
    /// Exact count when computed combinatorially, else VF2 count.
    pub count: u64,
    /// "vf2" or "combinatorial" (+ vf2 cross-check when both ran).
    pub count_method: String,
    pub vf2_count: Option<u64>,
    pub vf2_truncated: bool,
    pub samples: Vec<Vec<String>>,
    pub seconds: f64,
    pub notes: String,
}

fn node_types(g: &Graph, names: &[&str]) -> Vec<u8> {
    names
        .iter()
        .filter_map(|n| g.type_names.iter().position(|t| t == n).map(|i| i as u8))
        .collect()
}

fn samples_to_ids(g: &Graph, samples: Vec<Vec<u32>>) -> Vec<Vec<String>> {
    samples
        .into_iter()
        .map(|m| {
            m.into_iter()
                .map(|v| g.nodes[v as usize].id.clone())
                .collect()
        })
        .collect()
}

fn any() -> PatternNode {
    PatternNode {
        types: None,
        min_degree: None,
    }
}

pub fn motif_triangle(g: &Graph) -> MotifReceipt {
    let t0 = std::time::Instant::now();
    let pat = Pattern {
        nodes: vec![any(), any(), any()],
        edges: vec![(0, 1, None), (1, 2, None), (0, 2, None)],
        non_edges: vec![],
        monotone: true,
    };
    let r = vf2_match(g, &pat, MOTIF_CAP, MOTIF_SAMPLE_CAP);
    MotifReceipt {
        motif: "triangle".into(),
        version: "v1".into(),
        count: r.count as u64,
        count_method: "vf2".into(),
        vf2_count: Some(r.count as u64),
        vf2_truncated: r.truncated,
        samples: samples_to_ids(g, r.samples),
        seconds: t0.elapsed().as_secs_f64(),
        notes: "3-clique, any node/edge types, monotone enumeration (each triangle once)".into(),
    }
}

/// Exact wedge count: sum over hub nodes of C(spokes, 2) for the given
/// (hub type, spoke type, predicates) shape.
fn wedge_count_exact(g: &Graph, hub_types: &[u8], spoke_types: &[u8], preds: &[u8]) -> u64 {
    let mut total: u64 = 0;
    for v in 0..g.n_nodes() {
        if !hub_types.contains(&g.nodes[v].type_id) {
            continue;
        }
        // wave86: count DISTINCT spoke nodes; one doc linked by both
        // listed_in and parent was two spokes, inventing a phantom wedge.
        let mut spoke_set = std::collections::HashSet::new();
        for &(u, p) in &g.und_typed[v] {
            if preds.contains(&p)
                && g.nodes
                    .get(u as usize)
                    .is_some_and(|n| spoke_types.contains(&n.type_id))
            {
                spoke_set.insert(u);
            }
        }
        let spokes = spoke_set.len() as u64;
        total += spokes * spokes.saturating_sub(1) / 2;
    }
    total
}

pub fn motif_common_neighbor(g: &Graph) -> MotifReceipt {
    let t0 = std::time::Instant::now();
    let folders = node_types(g, &["folder"]);
    let docs = node_types(g, &["document"]);
    let exact = wedge_count_exact(g, &folders, &docs, &[PRED_LISTED_IN, PRED_PARENT]);
    // VF2 enumeration for instances (capped) + cross-check when complete.
    let pat = Pattern {
        nodes: vec![
            PatternNode {
                types: Some(docs.clone()),
                min_degree: None,
            },
            PatternNode {
                types: Some(folders.clone()),
                min_degree: None,
            },
            PatternNode {
                types: Some(docs.clone()),
                min_degree: None,
            },
        ],
        edges: vec![(0, 1, None), (1, 2, None)],
        non_edges: vec![],
        monotone: true, // endpoints ordered: each wedge once
    };
    let r = vf2_match(g, &pat, MOTIF_CAP, MOTIF_SAMPLE_CAP);
    let cross = if !r.truncated {
        if r.count as u64 == exact {
            "vf2 count == combinatorial count (cross-check passed)".to_string()
        } else {
            format!(
                "CROSS-CHECK MISMATCH: vf2={} combinatorial={} (investigate)",
                r.count, exact
            )
        }
    } else {
        "vf2 truncated at cap; combinatorial count is the exact figure".to_string()
    };
    MotifReceipt {
        motif: "common-neighbor-doc-folder-doc".into(),
        version: "v1".into(),
        count: exact,
        count_method: "combinatorial".into(),
        vf2_count: Some(r.count as u64),
        vf2_truncated: r.truncated,
        samples: samples_to_ids(g, r.samples),
        seconds: t0.elapsed().as_secs_f64(),
        notes: format!(
            "two documents sharing one folder (listed_in or parent). {}",
            cross
        ),
    }
}

/// Exact star count: sum over centres of C(deg, k) for k leaves.
fn star_count_exact(g: &Graph, k: u64, min_degree: Option<usize>) -> u64 {
    let mut total: u64 = 0;
    for v in 0..g.n_nodes() {
        let d = g.und_degree(v) as u64;
        if let Some(md) = min_degree {
            if (d as usize) < md {
                continue;
            }
        }
        if d >= k {
            // C(d,3) for k=3; general small-k loop otherwise.
            let mut c = 1u64;
            for i in 0..k {
                c = c * (d - i) / (i + 1);
            }
            total += c;
        }
    }
    total
}

pub fn motif_star3(g: &Graph) -> MotifReceipt {
    let t0 = std::time::Instant::now();
    let exact = star_count_exact(g, 3, None);
    let pat = Pattern {
        nodes: vec![any(), any(), any(), any()],
        edges: vec![(0, 1, None), (0, 2, None), (0, 3, None)],
        non_edges: vec![],
        monotone: true,
    };
    let r = vf2_match(g, &pat, MOTIF_CAP, MOTIF_SAMPLE_CAP);
    MotifReceipt {
        motif: "star-3".into(),
        version: "v1".into(),
        count: exact,
        count_method: "combinatorial".into(),
        vf2_count: Some(r.count as u64),
        vf2_truncated: r.truncated,
        samples: samples_to_ids(g, r.samples),
        seconds: t0.elapsed().as_secs_f64(),
        notes: "centre + 3 distinct leaves, any types. VF2 enumerates instances (capped); exact count is combinatorial sum of C(deg,3).".into(),
    }
}

pub fn motif_broker_star3(g: &Graph) -> MotifReceipt {
    let t0 = std::time::Instant::now();
    // Anti-edge enumeration is expensive on hubs, so VF2 runs with the cap
    // and the count is reported as a lower bound when truncated.
    let pat = Pattern {
        nodes: vec![any(), any(), any(), any()],
        edges: vec![(0, 1, None), (0, 2, None), (0, 3, None)],
        non_edges: vec![(1, 2), (1, 3), (2, 3)],
        monotone: true,
    };
    let r = vf2_match(g, &pat, MOTIF_CAP, MOTIF_SAMPLE_CAP);
    let method = if r.truncated {
        "vf2-lower-bound"
    } else {
        "vf2"
    };
    MotifReceipt {
        motif: "broker-star-3".into(),
        version: "v1".into(),
        count: r.count as u64,
        count_method: method.into(),
        vf2_count: Some(r.count as u64),
        vf2_truncated: r.truncated,
        samples: samples_to_ids(g, r.samples),
        seconds: t0.elapsed().as_secs_f64(),
        notes: "centre + 3 leaves, leaves pairwise NON-adjacent (broker: the centre is the only bridge). Count is exact only if not truncated.".into(),
    }
}

pub fn motif_path_through_hub(g: &Graph) -> MotifReceipt {
    let t0 = std::time::Instant::now();
    let exact = star_count_exact(g, 2, Some(HUB_MIN_DEGREE));
    let pat = Pattern {
        nodes: vec![
            any(),
            PatternNode {
                types: None,
                min_degree: Some(HUB_MIN_DEGREE),
            },
            any(),
        ],
        edges: vec![(0, 1, None), (1, 2, None)],
        non_edges: vec![],
        monotone: true,
    };
    let r = vf2_match(g, &pat, MOTIF_CAP, MOTIF_SAMPLE_CAP);
    MotifReceipt {
        motif: "path-through-hub".into(),
        version: "v1".into(),
        count: exact,
        count_method: "combinatorial".into(),
        vf2_count: Some(r.count as u64),
        vf2_truncated: r.truncated,
        samples: samples_to_ids(g, r.samples),
        seconds: t0.elapsed().as_secs_f64(),
        notes: format!("2-path A-H-B with deg(H) >= {} (hub threshold). Exact count = sum over hubs of C(deg,2).", HUB_MIN_DEGREE),
    }
}

/// Broker fraction for the top hubs: fraction of leaf pairs NOT directly
/// connected (1.0 = pure broker, 0.0 = clique neighbourhood).
#[derive(Debug, Clone, Serialize)]
pub struct BrokerStat {
    pub node_id: String,
    pub node_type: String,
    pub degree: usize,
    pub leaf_pairs: u64,
    pub connected_leaf_pairs: u64,
    pub broker_fraction: f64,
}

pub fn broker_stats(g: &Graph, top_n: usize) -> Vec<BrokerStat> {
    let mut hubs: Vec<usize> = (0..g.n_nodes()).collect();
    hubs.sort_by(|&a, &b| g.und_degree(b).cmp(&g.und_degree(a)).then(a.cmp(&b)));
    hubs.truncate(top_n);
    let mut out = Vec::new();
    for &h in &hubs {
        // Wave119: inconsistent direct-API graph panicked here.
        let empty: &[u32] = &[];
        let nbrs = g.und_simple.get(h).map_or(empty, |v| v.as_slice());
        let d = nbrs.len() as u64;
        let leaf_pairs = d * d.saturating_sub(1) / 2;
        // Count connected leaf pairs via a hash set of neighbour ids.
        let nbr_set: std::collections::HashSet<u32> = nbrs.iter().copied().collect();
        let mut connected = 0u64;
        for &u in nbrs {
            for &w in g.und_simple.get(u as usize).map_or(empty, |v| v.as_slice()) {
                if w > u && nbr_set.contains(&w) {
                    connected += 1;
                }
            }
        }
        out.push(BrokerStat {
            node_id: g.nodes[h].id.clone(),
            node_type: g.type_name(h).to_string(),
            degree: nbrs.len(),
            leaf_pairs,
            connected_leaf_pairs: connected,
            broker_fraction: if leaf_pairs > 0 {
                1.0 - connected as f64 / leaf_pairs as f64
            } else {
                1.0
            },
        });
    }
    out
}

/// Time-window co-occurrence: doc-folder-doc wedges where both documents
/// carry a provider timestamp within 24 h of each other.
///
/// Timestamps TSV: `source_id \t kind \t normalized`. The join key is the
/// node id (document nodes are Drive file ids, same key space as
/// timestamps.source_id). Only kinds starting with `provider_` are used
/// (file metadata time, not index-operation time).
pub struct TimeCooccurrence {
    pub pairs_within_window: u64,
    pub wedges_with_both_timestamped: u64,
    pub doc_nodes_with_timestamp: usize,
    pub doc_nodes_total: usize,
    pub samples: Vec<(String, String, String, i64)>, // docA, docB, folder, dt_secs
}
pub fn motif_time_window(g: &Graph, ts: &HashMap<u32, Vec<(String, i64)>>) -> TimeCooccurrence {
    let folders = node_types(g, &["folder"]);
    let docs = node_types(g, &["document"]);
    let doc_total = g.nodes.iter().filter(|n| docs.contains(&n.type_id)).count();
    let doc_with_ts = g
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| docs.contains(&n.type_id))
        .filter(|(v, _)| {
            ts.get(&(*v as u32))
                .is_some_and(|es| es.iter().any(|(k, _)| k.starts_with("provider_")))
        })
        .count();

    // Earliest provider timestamp per node (one representative time).
    let rep_time = |v: u32| -> Option<i64> {
        ts.get(&v).and_then(|v| {
            v.iter()
                .filter(|(k, _)| k.starts_with("provider_"))
                .map(|(_, t)| *t)
                .min()
        })
    };

    let mut pairs_within = 0u64;
    let mut wedges_both = 0u64;
    let mut samples: Vec<(String, String, String, i64)> = Vec::new();
    for v in 0..g.n_nodes() {
        if !folders.contains(&g.nodes[v].type_id) {
            continue;
        }
        // Member docs with timestamps (one entry per doc: earliest time).
        let mut member_map: HashMap<u32, i64> = HashMap::new();
        for &(u, p) in g.und_typed.get(v).map_or(&[][..], |x| x.as_slice()) {
            if (p == PRED_LISTED_IN || p == PRED_PARENT)
                && g.nodes
                    .get(u as usize)
                    .is_some_and(|n| docs.contains(&n.type_id))
            {
                if let Some(t) = rep_time(u) {
                    member_map.entry(u).or_insert(t);
                }
            }
        }
        if member_map.len() < 2 {
            continue;
        }
        let mut members: Vec<(u32, i64)> = member_map.into_iter().collect();
        // Deterministic on timestamp ties (HashMap order is not).
        members.sort_by_key(|&(u, t)| (t, u));
        wedges_both += (members.len() as u64) * ((members.len() as u64) - 1) / 2;
        // Sliding window: for each i, j is the first index outside the
        // 24 h window; pairs for i = j - i - 1.
        let mut j = 0usize;
        for i in 0..members.len() {
            if j < i + 1 {
                j = i + 1;
            }
            // i128 diff: extreme timestamps overflowed i64 subtraction.
            while j < members.len()
                && members[j].1 as i128 - members[i].1 as i128 <= TIME_WINDOW_SECS as i128
            {
                j += 1;
            }
            pairs_within += (j - i - 1) as u64;
            if samples.len() < MOTIF_SAMPLE_CAP {
                for k in (i + 1)..j {
                    if samples.len() >= MOTIF_SAMPLE_CAP {
                        break;
                    }
                    samples.push((
                        g.nodes[members[i].0 as usize].id.clone(),
                        g.nodes[members[k].0 as usize].id.clone(),
                        g.nodes[v].id.clone(),
                        (members[k].1 as i128 - members[i].1 as i128) as i64,
                    ));
                }
            }
        }
    }
    TimeCooccurrence {
        pairs_within_window: pairs_within,
        wedges_with_both_timestamped: wedges_both,
        doc_nodes_with_timestamp: doc_with_ts,
        doc_nodes_total: doc_total,
        samples,
    }
}
fn receipt_json(r: &MotifReceipt, sample_cap: usize) -> Value {
    let mut v = serde_json::to_value(r).unwrap();
    if let Some(o) = v.as_object_mut() {
        o.remove("seconds");
        if let Some(s) = o.get_mut("samples").and_then(|s| s.as_array_mut()) {
            s.truncate(sample_cap);
        }
    }
    v
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let extra: &[&str] = match op {
        "triangle" | "common_neighbor" | "star3" | "broker_star3" | "path_through_hub" => {
            &["sample_cap"]
        }
        "broker_stats" => &["sample_cap", "top_n"],
        "time_window" => &["sample_cap", "timestamps"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )))
        }
    };
    let mut allowed: Vec<&str> = vec!["n", "edges", "node_types", "node_ids", "type_names"];
    allowed.extend_from_slice(extra);
    check_fields(input, &allowed)?;
    let opt_cap = |key: &str, default: u64| -> Result<usize, OrganelleError> {
        match input.get(key) {
            None => Ok(default as usize),
            Some(v) => {
                let c = v.as_u64().ok_or_else(|| {
                    err(format!(
                        "{key} must be a non-negative integer, got {}",
                        shape(v)
                    ))
                })?;
                if c > 10_000 {
                    return Err(err(format!("{key} out of range")));
                }
                Ok(c as usize)
            }
        }
    };
    let sample_cap = opt_cap("sample_cap", 20)?;
    // wave86: mistyped top_n was masked by a malformed graph (validated
    // only after graph construction).
    let top_n = if op == "broker_stats" {
        opt_cap("top_n", 10)?
    } else {
        10
    };
    let g = graph_from_input(input)?;
    match op {
        "triangle" => Ok(receipt_json(&motif_triangle(&g), sample_cap)),
        "common_neighbor" => Ok(receipt_json(&motif_common_neighbor(&g), sample_cap)),
        "star3" => Ok(receipt_json(&motif_star3(&g), sample_cap)),
        "broker_star3" => Ok(receipt_json(&motif_broker_star3(&g), sample_cap)),
        "path_through_hub" => Ok(receipt_json(&motif_path_through_hub(&g), sample_cap)),
        "broker_stats" => Ok(
            serde_json::json!({"brokers": serde_json::to_value(broker_stats(&g, top_n)).unwrap()}),
        ),
        "time_window" => {
            let mut ts: HashMap<u32, Vec<(String, i64)>> = HashMap::new();
            let ts_v = field(input, "timestamps")?;
            let ts_arr = ts_v
                .as_array()
                .ok_or_else(|| err(format!("timestamps must be an array, got {}", shape(ts_v))))?;
            if ts_arr.len() > 100_000 {
                return Err(err("timestamps too long"));
            }
            for t in ts_arr {
                let a = t
                    .as_array()
                    .filter(|a| a.len() == 3)
                    .ok_or_else(|| err("timestamp [node,kind,epoch_secs]"))?;
                let node = a[0]
                    .as_u64()
                    .filter(|&v| (v as usize) < g.n_nodes())
                    .ok_or_else(|| err("timestamp node out of range"))?
                    as u32;
                let kind = a[1]
                    .as_str()
                    .filter(|s| clean_id(s))
                    .ok_or_else(|| {
                        err("timestamp kind must be a non-blank unpadded string, no invisible/control chars")
                    })?
                    .to_string();
                let epoch = a[2]
                    .as_i64()
                    .filter(|t| t.unsigned_abs() <= 253_402_300_800)
                    .ok_or_else(|| err("epoch_secs int in range"))?;
                ts.entry(node).or_default().push((kind, epoch));
            }
            let r = motif_time_window(&g, &ts);
            let samples: Vec<Value> = r.samples.iter().take(sample_cap)
                .map(|(a, b, f, dt)| serde_json::json!({"doc_a": a, "doc_b": b, "folder": f, "dt_secs": dt}))
                .collect();
            Ok(
                serde_json::json!({"pairs_within_window": r.pairs_within_window,
                "wedges_with_both_timestamped": r.wedges_with_both_timestamped,
                "doc_nodes_with_timestamp": r.doc_nodes_with_timestamp,
                "doc_nodes_total": r.doc_nodes_total, "samples": samples}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}

/// Closed input schema (wave86: schemas were open, optionals undeclared).
fn graph_schema(extra: &[(&str, serde_json::Value)], required_extra: &[&str]) -> Value {
    let mut props = serde_json::json!({
        "n": {"type": "integer", "minimum": 0, "maximum": 1000000},
        "edges": {"type": "array", "maxItems": 1000000, "items": {"type": "array", "minItems": 2, "maxItems": 3, "items": {"type": "integer", "minimum": 0}}},
        "node_types": {"type": "array", "maxItems": 1000000, "items": {"type": "integer", "minimum": 0, "maximum": 255}},
        "node_ids": {"type": "array", "maxItems": 1000000, "items": {"type": "string", "minLength": 1, "maxLength": 4096}},
        "type_names": {"type": "array", "minItems": 1, "maxItems": 256, "items": {"type": "string", "minLength": 1, "maxLength": 4096}},
        "sample_cap": {"type": "integer", "minimum": 0, "maximum": 10000, "default": 20}
    });
    for (k, v) in extra {
        props[k] = v.clone();
    }
    let mut required = vec!["n", "edges"];
    required.extend_from_slice(required_extra);
    serde_json::json!({"type": "object", "additionalProperties": false,
        "required": required, "properties": props})
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "motifs".to_string(),
        codon: "mo".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference motif counting organelle (inventory A13); node_types nonzero entries require type_names; identities no invisible/control; missing/null/mistyped fields distinct".to_string(),
        contracts: vec![
            Contract {
                op: "triangle".to_string(),
                description: "A13 triangle motif count + samples (VF2 monotone)".to_string(),
                input_schema: graph_schema(&[], &[]),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "common_neighbor".to_string(),
                description: "A13 doc-folder-doc wedge, combinatorial exact + VF2 cross-check"
                    .to_string(),
                input_schema: graph_schema(&[], &[]),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "star3".to_string(),
                description: "A13 star-3 exact count + VF2 samples".to_string(),
                input_schema: graph_schema(&[], &[]),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "broker_star3".to_string(),
                description: "A13 broker star-3 (non-adjacent leaves), VF2 count/lower bound"
                    .to_string(),
                input_schema: graph_schema(&[], &[]),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "path_through_hub".to_string(),
                description: "A13 A-H-B paths with deg(H)>=100, exact + VF2 samples".to_string(),
                input_schema: graph_schema(&[], &[]),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "broker_stats".to_string(),
                description: "A13 broker fraction for top hubs; top_n optional".to_string(),
                input_schema: graph_schema(
                    &[(
                        "top_n",
                        serde_json::json!({"type":"integer","minimum":0,"maximum":10000,"default":10}),
                    )],
                    &[],
                ),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "time_window".to_string(),
                description: "A13 doc-folder-doc co-occurrence within 24h from supplied timestamps"
                    .to_string(),
                input_schema: graph_schema(
                    &[(
                        "timestamps",
                        serde_json::json!({"type":"array","maxItems":100000,"items":{"type":"array","minItems":3,"maxItems":3}}),
                    )],
                    &["timestamps"],
                ),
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
