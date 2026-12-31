//! ref-vf2 (codon `vf`) — A12 VF2 typed subgraph matching, verbatim w1/src/vf2.rs:1-290; Graph shim only (node_types/type_names optional). ReadOnly, Proven.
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn clean_id(s: &str) -> Result<(), OrganelleError> {
    if s.is_empty()
        || s.trim() != s
        || s.len() > 4096
        || s.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '\u{00ad}'
                        | '\u{061c}'
                        | '\u{180e}'
                        | '\u{200b}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{feff}'
                )
        })
    {
        return Err(err(
            "ids/names must be non-blank, unpadded, <=4096, no controls",
        ));
    }
    Ok(())
}
fn u8_strict(v: &Value, what: &str) -> Result<u8, OrganelleError> {
    v.as_u64()
        .filter(|n| *n <= 255)
        .map(|n| n as u8)
        .ok_or_else(|| err(format!("{what} must be an integer in [0,255]")))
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
        self.type_names
            .get(self.nodes.get(v).map_or(usize::MAX, |n| n.type_id as usize))
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
}
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
    if n > 100_000 {
        return Err(err("n out of range"));
    }
    let edge_arr = input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?;
    if edge_arr.len() > 1_000_000 {
        return Err(err("edges exceeds 1000000"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for e in edge_arr {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| err("edge must be [a,b] or [a,b,pred]"))?;
        let (x, y) = (a[0].as_u64(), a[1].as_u64());
        let p = if a.len() == 3 {
            u8_strict(&a[2], "edge predicate")?
        } else {
            0
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x == y {
                    return Err(err("self-loop edges not allowed"));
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
                .ok_or_else(|| err("node_types must be an array"))?;
            if a.len() != n {
                return Err(err("node_types length must equal n"));
            }
            a.iter()
                .map(|v| u8_strict(v, "node_types entry"))
                .collect::<Result<_, _>>()?
        }
    };
    let ids: Vec<String> = match input.get("node_ids") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err("node_ids must be an array"))?;
            if a.len() != n {
                return Err(err("node_ids length must equal n"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for v in a {
                let id = v.as_str().ok_or_else(|| err("node_ids must be strings"))?;
                clean_id(id)?;
                if !seen.insert(id.to_string()) {
                    return Err(err("node_ids must be unique"));
                }
                out.push(id.to_string());
            }
            out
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
                .ok_or_else(|| err("type_names must be an array"))?;
            if a.len() > 100_000 {
                return Err(err("type_names exceeds 100000"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for v in a {
                let name = v
                    .as_str()
                    .ok_or_else(|| err("type_names must be strings"))?;
                clean_id(name)?;
                if !seen.insert(name.to_string()) {
                    return Err(err("type_names must be unique"));
                }
                out.push(name.to_string());
            }
            out
        }
    };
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
// VF2-style subgraph matching with typed pruning (R1 §1.5).
//
// Patterns are small undirected typed graphs: node-type constraints,
// edge-predicate constraints, minimum-degree constraints (hub patterns),
// anti-edge constraints (broker patterns), and an optional monotone
// ordering constraint that kills automorphic duplicates for symmetric
// patterns (each match enumerated once).
//
// The matcher runs over the undirected typed adjacency. Feasibility
// checks: node type, degree lower bound, adjacency to already-mapped
// neighbours (with predicate match when constrained), anti-edges, and
// monotone order. Pattern nodes are visited in a static order (degree
// desc, then constraint count desc) computed once.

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
    if cap == 0
        || pattern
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
            truncated: cap == 0,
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
                // One match beyond the cap exists: count is a lower
                // bound. Exactly cap matches is exact, not truncated.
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "match" => {
            check_fields(
                input,
                &[
                    "n",
                    "edges",
                    "node_types",
                    "node_ids",
                    "type_names",
                    "pattern",
                    "cap",
                    "sample_cap",
                ],
            )?;
            let cap = match input.get("cap") {
                None => 100_000usize,
                Some(v) => v
                    .as_u64()
                    .filter(|n| (1..=1_000_000).contains(n))
                    .ok_or_else(|| err("cap must be an integer in [1,1000000]"))?
                    as usize,
            };
            let sample_cap = match input.get("sample_cap") {
                None => 10usize,
                Some(v) => v
                    .as_u64()
                    .filter(|n| *n <= 10_000)
                    .ok_or_else(|| err("sample_cap must be an integer in [0,10000]"))?
                    as usize,
            };
            let g = graph_from_input(input)?;
            let pat = &input["pattern"];
            check_fields(pat, &["nodes", "edges", "non_edges", "monotone"])?;
            let nodes = pat["nodes"]
                .as_array()
                .ok_or_else(|| err("pattern.nodes required"))?;
            if nodes.is_empty() || nodes.len() > 16 {
                return Err(err("pattern 1..=16 nodes"));
            }
            let pn = nodes.len();
            let mut pat_nodes = Vec::new();
            for nd in nodes {
                check_fields(nd, &["types", "min_degree"])?;
                let types = match nd.get("types") {
                    None => None,
                    Some(v) => {
                        let a = v.as_array().ok_or_else(|| err("types must be an array"))?;
                        if a.len() > 256 {
                            return Err(err("types exceeds 256"));
                        }
                        let mut seen = std::collections::HashSet::new();
                        let mut out = Vec::new();
                        for t in a {
                            let t = u8_strict(t, "types entry")?;
                            if !seen.insert(t) {
                                return Err(err("types must be unique"));
                            }
                            out.push(t);
                        }
                        Some(out)
                    }
                };
                let min_degree = match nd.get("min_degree") {
                    None => None,
                    Some(v) => Some(
                        v.as_u64()
                            .filter(|n| *n <= 100_000)
                            .ok_or_else(|| err("min_degree must be an integer in [0,100000]"))?
                            as usize,
                    ),
                };
                pat_nodes.push(PatternNode { types, min_degree });
            }
            let parse_pairs =
                |key: &str,
                 allow_pred: bool|
                 -> Result<Vec<(usize, usize, Option<u8>)>, OrganelleError> {
                    let arr = match pat.get(key) {
                        None => return Ok(Vec::new()),
                        Some(v) => v
                            .as_array()
                            .ok_or_else(|| err(format!("pattern.{key} must be an array")))?,
                    };
                    if arr.len() > 120 {
                        return Err(err(format!("pattern.{key} exceeds 120")));
                    }
                    let mut seen = std::collections::HashSet::new();
                    let mut out = Vec::new();
                    for e in arr {
                        let e = e
                            .as_array()
                            .filter(|a| a.len() == 2 || (allow_pred && a.len() == 3))
                            .ok_or_else(|| err(format!("pattern.{key} entries malformed")))?;
                        let a = e[0]
                            .as_u64()
                            .ok_or_else(|| err("pattern edge index must be an integer"))?
                            as usize;
                        let b = e[1]
                            .as_u64()
                            .ok_or_else(|| err("pattern edge index must be an integer"))?
                            as usize;
                        if a >= pn || b >= pn {
                            return Err(err("pattern edge out of range"));
                        }
                        if a == b {
                            return Err(err("pattern self-edges not allowed"));
                        }
                        let key_pair = (a.min(b), a.max(b));
                        if !seen.insert(key_pair) {
                            return Err(err(format!("pattern.{key} duplicates not allowed")));
                        }
                        let pred = if e.len() == 3 {
                            Some(u8_strict(&e[2], "pattern predicate")?)
                        } else {
                            None
                        };
                        out.push((a, b, pred));
                    }
                    Ok(out)
                };
            let pat_edges = parse_pairs("edges", true)?;
            let pat_non = parse_pairs("non_edges", false)?;
            {
                let edge_set: std::collections::HashSet<(usize, usize)> = pat_edges
                    .iter()
                    .map(|&(a, b, _)| (a.min(b), a.max(b)))
                    .collect();
                if pat_non
                    .iter()
                    .any(|&(a, b, _)| edge_set.contains(&(a.min(b), a.max(b))))
                {
                    return Err(err("pattern edge/non-edge conflict"));
                }
            }
            let monotone = match pat.get("monotone") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err("monotone must be a boolean"))?,
            };
            let pattern = Pattern {
                nodes: pat_nodes,
                edges: pat_edges,
                non_edges: pat_non.into_iter().map(|(a, b, _)| (a, b)).collect(),
                monotone,
            };
            let r = vf2_match(&g, &pattern, cap, sample_cap);
            Ok(
                serde_json::json!({"count": r.count, "truncated": r.truncated, "samples": r.samples}),
            )
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "vf2".to_string(),
        codon: "vf".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference VF2 subgraph matching organelle (inventory A12)".to_string(),
        contracts: vec![Contract {
            op: "match".to_string(),
            description: "VF2 typed subgraph match count+samples; cap/sample_cap optional"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"n":{"type":"integer","minimum":0,"maximum":100000},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}},"maxItems":1000000},"node_types":{"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"maxItems":100000},"node_ids":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"type_names":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"pattern":{"type":"object","additionalProperties":false,"properties":{"nodes":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{"types":{"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"maxItems":256},"min_degree":{"type":"integer","minimum":0,"maximum":100000}}},"maxItems":16,"minItems":1},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}},"maxItems":120},"non_edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}},"maxItems":120},"monotone":{"type":"boolean","default":false}},"required":["nodes"]},"cap":{"type":"integer","minimum":1,"maximum":1000000,"default":100000},"sample_cap":{"type":"integer","minimum":0,"maximum":10000,"default":10}},"required":["n","edges","pattern"]}),
            mutation_class: None,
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
