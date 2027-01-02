//! ref-components (codon `cc`) — A07 iterative-DFS components + A09 double-sweep diameter in profiles, verbatim w1/src/components.rs:17-423; Graph shim only. ReadOnly, Proven.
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

/// Wave153: extended invisible set (variation selectors incl.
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
/// Wave153: name the actual JSON shape; missing vs null vs mistyped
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
fn clean_identity(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    let n_v = field(input, "n")?;
    let n = n_v.as_u64().ok_or_else(|| {
        err(format!(
            "n must be an integer in [0, 1000000], got {}",
            shape(n_v)
        ))
    })? as usize;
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
        for (j, v) in a.iter().enumerate() {
            if v.as_u64().is_none() {
                return Err(err(format!(
                    "edges[{ei}][{j}] must be an integer, got {}",
                    shape(v)
                )));
            }
        }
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
            let mut ids = Vec::with_capacity(n);
            for v in a {
                let id = v.as_str().filter(|s| clean_identity(s)).ok_or_else(|| {
                    err("node_ids entries must be non-blank unpadded strings <=4096 bytes, no invisible/control")
                })?;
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
                        .filter(|s| clean_identity(s))
                        .map(String::from)
                        .ok_or_else(|| err("type_names entries must be non-blank unpadded strings, no invisible/control"))
                })
                .collect::<Result<Vec<String>, OrganelleError>>()?;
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
    // Wave153: nonzero node_types without type_names silently merged
    // every type into "?" in profiles.
    if input.get("type_names").is_none() && types.iter().any(|&t| t != 0) {
        return Err(err("node_types nonzero entries require type_names"));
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
use std::collections::{BTreeMap, HashMap, HashSet};
pub struct ComponentsIter {
    /// Component id per node (0..n_components), renumbered by descending size.
    pub comp: Vec<u32>,
    /// Sizes, sorted descending.
    pub sizes: Vec<usize>,
    pub n_singletons: usize,
}

/// Iterative DFS connected components over the undirected simple graph.
/// Explicit `Vec<u32>` stack; a node is marked visited when PUSHED (not when
/// popped), so each node enters the stack exactly once.
pub fn connected_components_iterative(g: &Graph) -> ComponentsIter {
    let n = g.n_nodes();
    let mut comp = vec![u32::MAX; n];
    let mut sizes: Vec<usize> = Vec::new();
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
            for &w in g.und_simple.get(v as usize).map_or(&[][..], |a| a) {
                let w = w as usize;
                if w < n && comp[w] == u32::MAX {
                    comp[w] = cid;
                    stack.push(w as u32);
                }
            }
        }
        sizes.push(size);
    }
    // Renumber by descending size (same convention as the union-find
    // version; ties by first-seen component id).
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[b].cmp(&sizes[a]).then(a.cmp(&b)));
    let mut new_id = vec![0u32; sizes.len()];
    let mut new_sizes = vec![0usize; sizes.len()];
    for (new, &old) in order.iter().enumerate() {
        new_id[old] = new as u32;
        new_sizes[new] = sizes[old];
    }
    for c in comp.iter_mut() {
        *c = new_id[*c as usize];
    }
    let n_singletons = new_sizes.iter().filter(|&&s| s == 1).count();
    ComponentsIter {
        comp,
        sizes: new_sizes,
        n_singletons,
    }
}

/// Partition equality, immune to component-id renumbering.
pub fn partitions_equal(a: &[u32], b: &[u32]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    // Canonical relabelling by first occurrence: two partitions are
    // equal iff their canonical forms are identical. (The previous
    // (size, min-node) signature collided for distinct partitions
    // such as {0,4}|{1,2,3} vs {0,2}|{1,3,4}.)
    let canon = |comp: &[u32]| -> Vec<u32> {
        let mut map: HashMap<u32, u32> = HashMap::new();
        comp.iter()
            .map(|&c| {
                let next = map.len() as u32;
                *map.entry(c).or_insert(next)
            })
            .collect()
    };
    canon(a) == canon(b)
}

#[derive(Debug, Clone, Serialize)]
pub struct SizeBucket {
    pub label: String,
    pub min_size: usize,
    pub max_size: Option<usize>,
    pub n_components: usize,
    pub n_nodes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SizeDistribution {
    pub n_components: usize,
    pub n_singletons: usize,
    pub n_nodes: usize,
    pub largest: usize,
    pub mean_size: f64,
    pub median_size: usize,
    pub p90_size: usize,
    pub p99_size: usize,
    /// Gini coefficient over component sizes (0 = all equal, →1 = one giant).
    pub gini: f64,
    /// Share of nodes in the top-1 / top-10 / top-100 components.
    pub top1_share: f64,
    pub top10_share: f64,
    pub top100_share: f64,
    /// (size, count) histogram, ascending size.
    pub hist: Vec<(usize, usize)>,
    pub buckets: Vec<SizeBucket>,
}

pub fn size_distribution(sizes: &[usize]) -> SizeDistribution {
    // A zero entry is not a component.
    let sizes: Vec<usize> = sizes.iter().copied().filter(|&s| s > 0).collect();
    let sizes = &sizes[..];
    let n_comp = sizes.len();
    let n_nodes: usize = sizes.iter().sum();
    let mut sorted = sizes.to_vec();
    sorted.sort_unstable();
    let quantile = |q: f64| -> usize {
        if sorted.is_empty() {
            return 0;
        }
        let idx = ((sorted.len() as f64 - 1.0) * q).round() as usize;
        sorted[idx]
    };
    // Gini over sizes: sum_i sum_j |x_i - x_j| / (2 n^2 mean), via the
    // sorted shortcut sum (2i - n - 1) x_i / (n * sum).
    let gini = if n_nodes == 0 || n_comp == 0 {
        0.0
    } else {
        let mut acc: i128 = 0;
        for (i, &x) in sorted.iter().enumerate() {
            acc += (2 * i as i128 - n_comp as i128 + 1) * x as i128;
        }
        acc as f64 / (n_comp as f64 * n_nodes as f64)
    };
    let mut desc = sizes.to_vec();
    desc.sort_unstable_by(|a, b| b.cmp(a));
    let share = |k: usize| -> f64 {
        if n_nodes == 0 {
            0.0
        } else {
            desc.iter().take(k).sum::<usize>() as f64 / n_nodes as f64
        }
    };
    let mut hist_map: BTreeMap<usize, usize> = BTreeMap::new();
    for &s in sizes {
        *hist_map.entry(s).or_insert(0) += 1;
    }
    let bounds: [(usize, Option<usize>, &str); 6] = [
        (1, Some(1), "1 (singleton)"),
        (2, Some(9), "2-9"),
        (10, Some(99), "10-99"),
        (100, Some(999), "100-999"),
        (1000, Some(9999), "1000-9999"),
        (10000, None, "10000+"),
    ];
    let mut buckets = Vec::new();
    for (lo, hi, label) in bounds {
        let mut nc = 0usize;
        let mut nn = 0usize;
        for &s in sizes {
            if s >= lo && hi.map(|h| s <= h).unwrap_or(true) {
                nc += 1;
                nn += s;
            }
        }
        buckets.push(SizeBucket {
            label: label.to_string(),
            min_size: lo,
            max_size: hi,
            n_components: nc,
            n_nodes: nn,
        });
    }
    SizeDistribution {
        n_components: n_comp,
        n_singletons: sizes.iter().filter(|&&s| s == 1).count(),
        n_nodes,
        largest: desc.first().copied().unwrap_or(0),
        mean_size: if n_comp == 0 {
            0.0
        } else {
            n_nodes as f64 / n_comp as f64
        },
        median_size: quantile(0.5),
        p90_size: quantile(0.90),
        p99_size: quantile(0.99),
        gini,
        top1_share: share(1),
        top10_share: share(10),
        top100_share: share(100),
        hist: hist_map.into_iter().collect(),
        buckets,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HubEntry {
    pub node_id: String,
    pub node_type: String,
    pub und_degree: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComponentProfile {
    pub rank: usize,
    pub component_id: u32,
    pub size: usize,
    pub share_of_nodes: f64,
    pub nodes_by_type: Vec<(String, usize)>,
    pub nodes_code: usize,
    pub nodes_knowledge: usize,
    pub internal_directed_edges: usize,
    pub internal_undirected_pairs: usize,
    /// m - n + 1 (independent cycles; 0 = tree).
    pub cyclomatic_number: usize,
    /// 2m / (n (n-1)) on undirected pairs.
    pub density: f64,
    pub mean_und_degree: f64,
    pub max_und_degree: usize,
    pub n_leaves_deg1: usize,
    pub top_hubs: Vec<HubEntry>,
    pub predicates: Vec<(String, usize)>,
    /// Double-sweep BFS lower bound on the diameter (exact on trees).
    pub diameter_lower_bound: usize,
    /// Distance histogram from the peripheral sweep source (distance, count).
    pub bfs_depth_hist: Vec<(usize, usize)>,
    pub bridges_inside: usize,
    pub bridge_fraction_of_pairs: f64,
}

/// BFS restricted to one component; returns (farthest node, its distance,
/// full distance map as (node -> dist) for members only via a dense vec).
fn bfs_component(g: &Graph, comp: &[u32], cid: u32, start: usize) -> (usize, usize, Vec<i64>) {
    let n = g.n_nodes();
    if start >= n {
        return (0, 0, vec![-1i64; n]);
    }
    let mut dist = vec![-1i64; n];
    let mut queue: Vec<u32> = Vec::new();
    let mut head = 0usize;
    dist[start] = 0;
    queue.push(start as u32);
    let mut far = start;
    while head < queue.len() {
        let v = queue[head] as usize;
        head += 1;
        for &w in g.und_simple.get(v).map_or(&[][..], |a| a) {
            let w = w as usize;
            if w < n && comp.get(w) == Some(&cid) && dist[w] < 0 {
                dist[w] = dist[v] + 1;
                if dist[w] > dist[far] {
                    far = w;
                }
                queue.push(w as u32);
            }
        }
    }
    (far, dist[far] as usize, dist)
}

/// Profiles for the `top_k` largest components. `bridges` is the global
/// bridge set (from `crate::bridges`) used for per-component bridge counts.
pub fn profile_components(
    g: &Graph,
    comp: &[u32],
    sizes: &[usize],
    bridges: &HashSet<(u32, u32)>,
    top_k: usize,
) -> Vec<ComponentProfile> {
    let n = g.n_nodes();
    let k = top_k.min(sizes.len());
    // Members per top component (only top-k are profiled).
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); k];
    for (v, &cv) in comp.iter().enumerate().take(n) {
        let c = cv as usize;
        if c < k {
            members[c].push(v);
        }
    }
    // Internal directed edges + predicate counts per top component (one pass).
    let mut int_dir = vec![0usize; k];
    let mut pred_counts: Vec<HashMap<u8, usize>> = vec![HashMap::new(); k];
    for &(s, _o, p) in &g.edges {
        let Some(&cv) = comp.get(s as usize) else {
            continue;
        };
        let c = cv as usize;
        if c < k {
            int_dir[c] += 1;
            *pred_counts[c].entry(p).or_insert(0) += 1;
        }
    }
    // Internal undirected pairs + bridges inside, per top component.
    let mut int_pairs = vec![0usize; k];
    let mut bridges_in = vec![0usize; k];
    {
        let mut seen: HashSet<(u32, u32)> = HashSet::new();
        for &(s, o, _) in &g.edges {
            let (a, b) = if s < o { (s, o) } else { (o, s) };
            if !seen.insert((a, b)) {
                continue;
            }
            let Some(&cv) = comp.get(s as usize) else {
                continue;
            };
            let c = cv as usize;
            if c < k {
                int_pairs[c] += 1;
                if bridges.contains(&(a, b)) {
                    bridges_in[c] += 1;
                }
            }
        }
    }

    let mut out = Vec::new();
    for cid in 0..k {
        let mem = &members[cid];
        let size = mem.len();
        let mut type_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut n_code = 0usize;
        let mut n_know = 0usize;
        let mut deg_sum = 0usize;
        let mut max_deg = 0usize;
        let mut n_leaves = 0usize;
        let mut hubs: Vec<usize> = mem.clone();
        for &v in mem {
            *type_counts.entry(g.type_name(v).to_string()).or_insert(0) += 1;
            if g.nodes[v].graph == GRAPH_CODE {
                n_code += 1;
            } else {
                n_know += 1;
            }
            let d = g.und_degree(v);
            deg_sum += d;
            if d > max_deg {
                max_deg = d;
            }
            if d == 1 {
                n_leaves += 1;
            }
        }
        hubs.sort_by(|&a, &b| g.und_degree(b).cmp(&g.und_degree(a)).then(a.cmp(&b)));
        hubs.truncate(5);
        let mut nodes_by_type: Vec<(String, usize)> = type_counts.into_iter().collect();
        nodes_by_type.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut preds: Vec<(String, usize)> = pred_counts[cid]
            .iter()
            .map(|(&p, &c)| {
                // Unknown predicates each keep their identity instead
                // of merging into duplicate "?" entries.
                let label = if p <= 5 {
                    predicate_name(p).to_string()
                } else {
                    format!("predicate_{p}")
                };
                (label, c)
            })
            .collect();
        preds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

        // Diameter lower bound: double-sweep BFS (exact on trees, a lower
        // bound in general). Depth histogram from the peripheral source.
        let (diameter_lb, depth_hist) = if size <= 1 {
            (0usize, vec![(0usize, size)])
        } else {
            let (a, _, _) = bfs_component(g, comp, cid as u32, mem[0]);
            let (_b, ecc_a, dist_a) = bfs_component(g, comp, cid as u32, a);
            let mut h: BTreeMap<usize, usize> = BTreeMap::new();
            for &v in mem {
                let d = dist_a.get(v).copied().unwrap_or(-1);
                if d >= 0 {
                    *h.entry(d as usize).or_insert(0) += 1;
                }
            }
            (ecc_a, h.into_iter().collect())
        };
        let cyclo = (int_pairs[cid] + 1).saturating_sub(size); // pairs - nodes + 1
        let density = if size > 1 {
            2.0 * int_pairs[cid] as f64 / (size as f64 * (size as f64 - 1.0))
        } else {
            0.0
        };
        out.push(ComponentProfile {
            rank: cid,
            component_id: cid as u32,
            size,
            share_of_nodes: if n == 0 { 0.0 } else { size as f64 / n as f64 },
            nodes_by_type,
            nodes_code: n_code,
            nodes_knowledge: n_know,
            internal_directed_edges: int_dir[cid],
            internal_undirected_pairs: int_pairs[cid],
            cyclomatic_number: cyclo,
            density,
            mean_und_degree: if size == 0 {
                0.0
            } else {
                deg_sum as f64 / size as f64
            },
            max_und_degree: max_deg,
            n_leaves_deg1: n_leaves,
            top_hubs: hubs
                .into_iter()
                .map(|v| HubEntry {
                    node_id: g.nodes[v].id.clone(),
                    node_type: g.type_name(v).to_string(),
                    und_degree: g.und_degree(v),
                })
                .collect(),
            predicates: preds,
            diameter_lower_bound: diameter_lb,
            bfs_depth_hist: depth_hist,
            bridges_inside: bridges_in[cid],
            bridge_fraction_of_pairs: if int_pairs[cid] == 0 {
                0.0
            } else {
                bridges_in[cid] as f64 / int_pairs[cid] as f64
            },
        });
    }
    out
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "components" => {
            check_fields(
                input,
                &[
                    "n",
                    "edges",
                    "node_types",
                    "node_ids",
                    "type_names",
                    "bridges",
                    "top_k",
                ],
            )?;
            // Optionals validated before the graph so their mistypes are
            // not masked by a malformed graph.
            let top_k = match input.get("top_k") {
                None => 5,
                Some(v) => v.as_u64().ok_or_else(|| {
                    err(format!(
                        "top_k must be an integer in [0, 1000], got {}",
                        shape(v)
                    ))
                })? as usize,
            };
            if top_k > 1000 {
                return Err(err("top_k out of range"));
            }
            if let Some(v) = input.get("bridges") {
                let a = v
                    .as_array()
                    .ok_or_else(|| err(format!("bridges must be an array, got {}", shape(v))))?;
                if a.len() > 100_000 {
                    return Err(err("bridges too long"));
                }
                for e in a {
                    let e = e
                        .as_array()
                        .filter(|e| e.len() == 2)
                        .ok_or_else(|| err("bridge must be [a,b]"))?;
                    if e[0].as_u64().is_none() || e[1].as_u64().is_none() {
                        return Err(err("bridge endpoint out of range"));
                    }
                }
            }
            let g = graph_from_input(input)?;
            let r = connected_components_iterative(&g);
            let dist = size_distribution(&r.sizes);
            let bridges: HashSet<(u32, u32)> = match input.get("bridges") {
                None => HashSet::new(),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("bridges must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 100_000 {
                        return Err(err("bridges too long"));
                    }
                    let edge_pairs: HashSet<(u32, u32)> = g
                        .edges
                        .iter()
                        .map(|&(s, o, _)| if s < o { (s, o) } else { (o, s) })
                        .collect();
                    let mut set = HashSet::new();
                    for e in a {
                        let e = e
                            .as_array()
                            .filter(|e| e.len() == 2)
                            .ok_or_else(|| err("bridge must be [a,b]"))?;
                        let (x, y) = match (e[0].as_u64(), e[1].as_u64()) {
                            (Some(x), Some(y))
                                if (x as usize) < g.n_nodes()
                                    && (y as usize) < g.n_nodes()
                                    && x != y =>
                            {
                                (x as u32, y as u32)
                            }
                            _ => return Err(err("bridge endpoint out of range")),
                        };
                        // Undirected pair: normalize endpoint order.
                        let pair = if x < y { (x, y) } else { (y, x) };
                        if !edge_pairs.contains(&pair) {
                            return Err(err("bridge is not an edge in the graph"));
                        }
                        if !set.insert(pair) {
                            return Err(err("duplicate bridge"));
                        }
                    }
                    set
                }
            };
            if top_k.saturating_mul(g.n_nodes()) > 10_000_000 {
                return Err(err("top_k out of range"));
            }
            let profiles = profile_components(&g, &r.comp, &r.sizes, &bridges, top_k);
            Ok(serde_json::json!({"comp": r.comp, "sizes": r.sizes,
                "n_singletons": r.n_singletons,
                "size_distribution": serde_json::to_value(&dist).unwrap(),
                "profiles": serde_json::to_value(&profiles).unwrap(),
                "bridges_supplied": bridges.len()}))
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
        name: "components".to_string(), codon: "cc".to_string(),
        version: "1.0.0".to_string(), description: "Reference connected components + profile organelle (inventory A07, A09); n integer in [0, 1000000]; edges [a,b] or [a,b,pred]; node_types require type_names for nonzero types; top_k integer in [0, 1000]".to_string(),
        contracts: vec![Contract { op: "components".to_string(), description: "Iterative-DFS components + size distribution + top-k profiles (diameter LB); bridges/top_k optional".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}},"maxItems":1000000},"node_types":{"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"maxItems":1000000},"node_ids":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":1000000},"type_names":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":256,"minItems":1},"bridges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}},"maxItems":100000},"top_k":{"type":"integer","minimum":0,"maximum":1000,"default":5}},"required":["n","edges"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
