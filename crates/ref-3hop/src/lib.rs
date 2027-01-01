//! ref-3hop (codon `t3`) — A24 L3-norm, A25 L3-RA, A26 Katz-3, A27 raw L3, A28 imports-bipartite candidate generation, verbatim organelle/factory/jobs/3hop-linkpred-r2/assembly/src/u1.rs:9-23,65-74,401-411,460-660. TSV/held-file loaders replaced by explicit n/edges/node_types input. ReadOnly, Proven.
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

fn str_list(v: &Value, field: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{field}: array required, got {}", type_name(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str().map(|s| s.to_string()).ok_or_else(|| {
                err(format!(
                    "{field}[{i}]: string required, got {}",
                    type_name(x)
                ))
            })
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
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
pub const HOLDOUT_SEED: u64 = 0x5EED_2026_1119_A1;
pub const NEG_SEED: u64 = 0x5EED_2026_1119_B2;
pub const KATZ_BETA: f64 = 0.01;
pub const NEG_PER_POS: usize = 10;
pub const TOP_PER_MODEL: usize = 200;
pub const POOL_ESTIMATE: usize = 1_533_588;
pub const PRED_DEFINES: u8 = 0;
pub const PRED_LISTED_IN: u8 = 1;
pub const PRED_PARENT: u8 = 2;
pub const PRED_CONTAINS_LINK: u8 = 3;
pub const PRED_IMPORTS: u8 = 4;
pub const PRED_CONTAINS: u8 = 5;
pub const SUCCESS_P_AT_1000: f64 = 1.4e-2;
pub const SUCCESS_RECALL_AT_10000: f64 = 0.50;
pub const PRIMARY_MODEL: &str = "l3-norm";
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredCandidate {
    pub file: u32,
    pub dep: u32,
    pub l3_norm: f64,
    pub l3_ra: f64,
    pub katz3: f64,
    pub raw_l3: u32,
}
pub fn undirected_pairs(edges: &[(u32, u32, u8)]) -> Vec<(u32, u32, u8)> {
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    let mut out = Vec::new();
    for &(s, o, p) in edges {
        let key = if s < o { (s, o) } else { (o, s) };
        if seen.insert(key) {
            out.push((key.0, key.1, p));
        }
    }
    out
}
pub fn build_adj(n: usize, pairs: &[(u32, u32, u8)]) -> Vec<Vec<u32>> {
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(s, o, _) in pairs {
        let (a, b) = (s as usize, o as usize);
        if a >= n || b >= n {
            continue;
        }
        adj[a].push(o);
        adj[b].push(s);
    }
    for list in adj.iter_mut() {
        list.sort_unstable();
        list.dedup();
    }
    adj
}

pub fn bfs_distances(adj: &[Vec<u32>], src: usize, max_depth: usize) -> Vec<i64> {
    let n = adj.len();
    let mut dist = vec![-1i64; n];
    if src >= n {
        return dist;
    }
    dist[src] = 0;
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(src);
    while let Some(u) = queue.pop_front() {
        let d = dist[u];
        if d as usize >= max_depth {
            continue;
        }
        for &v in &adj[u] {
            let vi = v as usize;
            // Hand-built adjacency may name nodes outside the graph;
            // skip instead of panicking (wave63).
            if vi < n && dist[vi] == -1 {
                dist[vi] = d + 1;
                queue.push_back(vi);
            }
        }
    }
    dist
}

pub fn path_weight_l3_norm(deg_a: usize, deg_b: usize) -> f64 {
    if deg_a == 0 || deg_b == 0 {
        return 0.0;
    }
    1.0 / ((deg_a as f64 * deg_b as f64).sqrt())
}

pub fn path_weight_l3_ra(deg_a: usize, deg_b: usize) -> f64 {
    let a = if deg_a == 0 { 0.0 } else { 1.0 / deg_a as f64 };
    let b = if deg_b == 0 { 0.0 } else { 1.0 / deg_b as f64 };
    a + b
}

pub fn auc_mann_whitney(pos: &[f64], neg: &[f64]) -> f64 {
    if pos.is_empty() || neg.is_empty() {
        return f64::NAN;
    }
    // Non-finite scores produced a fake finite AUC; undefined -> NaN
    // (wave63, as ref-auc wave32).
    if pos.iter().chain(neg.iter()).any(|x| !x.is_finite()) {
        return f64::NAN;
    }
    let n_pos = pos.len();
    let n_neg = neg.len();
    let mut all: Vec<(f64, bool)> = Vec::with_capacity(n_pos + n_neg);
    for &p in pos {
        all.push((p, true));
    }
    for &n in neg {
        all.push((n, false));
    }
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let total = all.len();
    let mut ranks = vec![0.0f64; total];
    let mut i = 0;
    while i < total {
        let mut j = i;
        while j + 1 < total && all[j + 1].0 == all[i].0 {
            j += 1;
        }
        let avg = ((i + 1) as f64 + (j + 1) as f64) / 2.0;
        for r in ranks.iter_mut().take(j + 1).skip(i) {
            *r = avg;
        }
        i = j + 1;
    }
    let mut rank_sum_pos = 0.0f64;
    for (idx, &(_, is_pos)) in all.iter().enumerate() {
        if is_pos {
            rank_sum_pos += ranks[idx];
        }
    }
    let n_pos_f = n_pos as f64;
    let n_neg_f = n_neg as f64;
    (rank_sum_pos - n_pos_f * (n_pos_f + 1.0) / 2.0) / (n_pos_f * n_neg_f)
}

/// Innermost path-iteration budget for op-level candidate generation
/// (wave63): layered graphs reach 10^11 iterations within the n/edge
/// caps. The direct `generate_candidates` API stays unbounded for
/// callers who own their input size.
pub const CANDIDATE_WORK_BUDGET: u64 = 16_000_000;
pub fn generate_candidates(
    imp_adj: &[Vec<u32>],
    node_types: &[String],
    files: &[u32],
) -> Vec<ScoredCandidate> {
    generate_candidates_budgeted(imp_adj, node_types, files, u64::MAX)
        .expect("unbounded budget cannot trip")
}
fn generate_candidates_budgeted(
    imp_adj: &[Vec<u32>],
    node_types: &[String],
    files: &[u32],
    budget: u64,
) -> Result<Vec<ScoredCandidate>, OrganelleError> {
    let mut work: u64 = 0;
    let mut acc: HashMap<(u32, u32), (u32, f64, f64)> = HashMap::new();
    // Wave131: hand-built adjacency may be unsorted or carry duplicate
    // neighbours/files; the binary_search exclusion and raw path
    // counts assumed the sorted deduped shape build_adj produces.
    // Fast path: build_adj output is sorted/deduped; only hand-built
    // messy adjacency pays for seen-set dedup.
    let canonical = imp_adj.iter().all(|l| l.windows(2).all(|w| w[0] < w[1]));
    let mut seen_files: HashSet<u32> = HashSet::new();
    for &f in files {
        if !seen_files.insert(f) {
            continue;
        }
        let fi = f as usize;
        if fi >= imp_adj.len() {
            continue;
        }
        let nf = &imp_adj[fi];
        let nf_set: HashSet<u32> = if canonical {
            HashSet::new()
        } else {
            nf.iter().copied().collect()
        };
        let mut seen_a: HashSet<u32> = HashSet::new();
        for &a in nf {
            if !canonical && !seen_a.insert(a) {
                continue;
            }
            // Wave96: the a/b loops were uncounted — only the
            // innermost nb.len() charged the budget, so a hub
            // dependency's neighbour list was scanned per file for
            // free (billions of iterations, budget never tripped).
            work += 1;
            if work > budget {
                return Err(err(format!(
                    "candidates: work budget exceeded ({budget} path iterations)"
                )));
            }
            let ai = a as usize;
            if ai >= node_types.len() || node_types[ai] != "dependency" {
                continue;
            }
            let na = &imp_adj[ai];
            // Deduped degree once per visit, not per candidate.
            let deg_a = if canonical {
                na.len()
            } else {
                na.iter().collect::<HashSet<_>>().len()
            };
            let mut seen_b: HashSet<u32> = HashSet::new();
            for &b in na {
                if !canonical && !seen_b.insert(b) {
                    continue;
                }
                work += 1;
                if work > budget {
                    return Err(err(format!(
                        "candidates: work budget exceeded ({budget} path iterations)"
                    )));
                }
                let bi = b as usize;
                if bi >= node_types.len() || node_types[bi] != "file" {
                    continue;
                }
                if b == f {
                    continue;
                }
                let nb = &imp_adj[bi];
                work += nb.len() as u64;
                if work > budget {
                    return Err(err(format!(
                        "candidates: work budget exceeded ({budget} path iterations)"
                    )));
                }
                let deg_b = if canonical {
                    nb.len()
                } else {
                    nb.iter().collect::<HashSet<_>>().len()
                };
                let mut seen_d: HashSet<u32> = HashSet::new();
                for &d in nb {
                    if !canonical && !seen_d.insert(d) {
                        continue;
                    }
                    let di = d as usize;
                    if di >= node_types.len() || node_types[di] != "dependency" {
                        continue;
                    }
                    if if canonical {
                        nf.binary_search(&d).is_ok()
                    } else {
                        nf_set.contains(&d)
                    } {
                        continue;
                    }
                    let entry = acc.entry((f, d)).or_insert((0u32, 0.0, 0.0));
                    entry.0 += 1;
                    entry.1 += path_weight_l3_norm(deg_a, deg_b);
                    entry.2 += path_weight_l3_ra(deg_a, deg_b);
                }
            }
        }
    }
    let beta3 = KATZ_BETA.powi(3);
    let mut out: Vec<ScoredCandidate> = acc
        .into_iter()
        .map(|((file, dep), (raw, ln, lra))| ScoredCandidate {
            file,
            dep,
            l3_norm: ln,
            l3_ra: lra,
            katz3: raw as f64 * beta3,
            raw_l3: raw,
        })
        .collect();
    out.sort_by(|a, b| (a.file, a.dep).cmp(&(b.file, b.dep)));
    Ok(out)
}

pub fn rank_precision_recall(
    cands: &[ScoredCandidate],
    positives: &HashSet<(u32, u32)>,
    score: fn(&ScoredCandidate) -> f64,
    k: usize,
) -> (f64, f64) {
    let mut idx: Vec<usize> = (0..cands.len()).collect();
    idx.sort_by(|&i, &j| {
        let si = score(&cands[i]);
        let sj = score(&cands[j]);
        sj.partial_cmp(&si)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| (cands[i].file, cands[i].dep).cmp(&(cands[j].file, cands[j].dep)))
    });
    let kk = k.min(cands.len());
    if kk == 0 {
        return (0.0, 0.0);
    }
    let mut hits = 0usize;
    for &i in idx.iter().take(kk) {
        if positives.contains(&(cands[i].file, cands[i].dep)) {
            hits += 1;
        }
    }
    let precision = hits as f64 / kk as f64;
    let recall = if positives.is_empty() {
        0.0
    } else {
        hits as f64 / positives.len() as f64
    };
    (precision, recall)
}

fn score_l3_norm(c: &ScoredCandidate) -> f64 {
    c.l3_norm
}
fn score_l3_ra(c: &ScoredCandidate) -> f64 {
    c.l3_ra
}
fn score_katz3(c: &ScoredCandidate) -> f64 {
    c.katz3
}
fn score_raw_l3(c: &ScoredCandidate) -> f64 {
    c.raw_l3 as f64
}

fn three_hop_input(
    input: &Value,
) -> Result<(usize, Vec<(u32, u32, u8)>, Vec<String>, Vec<u32>), OrganelleError> {
    let n_v = req_field(input, "n")?;
    let n = integral_u64(n_v)
        .ok_or_else(|| err(format!("n: integer required, got {}", type_name(n_v))))?
        as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    // Cap and length before cloning every string (wave63).
    let nt_v = req_field(input, "node_types")?;
    let nt_arr = nt_v.as_array().ok_or_else(|| {
        err(format!(
            "node_types: array required, got {}",
            type_name(nt_v)
        ))
    })?;
    if nt_arr.len() > 1_000_000 {
        return Err(err("node_types: at most 1000000"));
    }
    if nt_arr.len() != n {
        return Err(err("node_types length must equal n"));
    }
    let node_types = str_list(req_field(input, "node_types")?, "node_types")?;
    // Wave96: invisible/padded/control type strings silently stopped
    // matching "file"/"dependency", dropping candidates with no error.
    if node_types.iter().any(|t| {
        t.is_empty()
            || t.len() > 64
            || t.trim() != t.as_str()
            || t.chars().any(|c| c.is_control() || is_invisible(c))
    }) {
        return Err(err("node_types[]: canonical type names, at most 64 bytes"));
    }
    if input["edges"].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
        return Err(err("edges: at most 1000000"));
    }
    let edges_v = req_field(input, "edges")?;
    let edges_arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges: array required, got {}", type_name(edges_v))))?;
    let mut edges = Vec::new();
    for (ei, e) in edges_arr.iter().enumerate() {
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
        match (integral_u64(&a[0]), integral_u64(&a[1])) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x != y {
                    // Absent pred defaults to 4 (imports); a present pred
                    // must be an in-range predicate id, never truncated
                    // or silently defaulted.
                    let pred = if a.len() == 3 {
                        match integral_u64(&a[2]) {
                            Some(p) if p <= 5 => p as u8,
                            _ => return Err(err("edge pred must be integer 0..=5")),
                        }
                    } else {
                        4
                    };
                    edges.push((x as u32, y as u32, pred));
                }
            }
            _ => return Err(err("edge out of range")),
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let files: Vec<u32> = match input.get("files") {
        Some(v) => {
            let a = v.as_array().ok_or_else(|| err("files: array required"))?;
            if a.len() > 1_000_000 {
                return Err(err("files: at most 1000000"));
            }
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for (fi, f) in a.iter().enumerate() {
                match integral_u64(f) {
                    // Duplicates deduplicated: a repeated file must not
                    // double-count its 3-hop paths.
                    Some(x) if (x as usize) < n => {
                        if seen.insert(x as u32) {
                            out.push(x as u32);
                        }
                    }
                    _ => {
                        return Err(err(format!(
                            "files[{fi}]: integer node id in range required, got {}",
                            type_name(f)
                        )))
                    }
                }
            }
            out
        }
        None => (0..n as u32)
            .filter(|&i| node_types[i as usize] == "file")
            .collect(),
    };
    Ok((n, edges, node_types, files))
}
fn top_by(cands: &[ScoredCandidate], score: fn(&ScoredCandidate) -> f64, k: usize) -> Vec<Value> {
    let mut idx: Vec<usize> = (0..cands.len()).collect();
    idx.sort_by(|&i, &j| {
        score(&cands[j])
            .partial_cmp(&score(&cands[i]))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then((cands[i].file, cands[i].dep).cmp(&(cands[j].file, cands[j].dep)))
    });
    idx.iter()
        .take(k)
        .map(|&i| serde_json::to_value(&cands[i]).unwrap())
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Per-op allowlists (wave63): unknown/cross-op fields were ignored,
    // so a typo'd top_k silently fell back to the default.
    let allowed: &[&str] = match op {
        "candidates" => &["n", "edges", "node_types", "files", "top_k"],
        "evaluate" => &["n", "edges", "node_types", "files", "positives"],
        "distances" => &["n", "edges", "node_types", "src", "max_depth"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed, op)?;
    // Optionals validated before graph conversion/compute, so neither
    // masks the other (wave63).
    let top_k = match input.get("top_k") {
        None => 10usize,
        Some(v) if v.is_null() => return Err(err("top_k: null not allowed")),
        Some(v) => match integral_u64(v) {
            Some(k) if (1..=10_000).contains(&k) => k as usize,
            _ => {
                return Err(err(format!(
                    "top_k: integer 1..=10000 required, got {}",
                    type_name(v)
                )))
            }
        },
    };
    let src = match input.get("src") {
        None if op == "distances" => return Err(err("src required")),
        None => None,
        Some(v) if v.is_null() => return Err(err("src: null not allowed")),
        Some(v) => Some(
            integral_u64(v)
                .ok_or_else(|| err(format!("src: integer required, got {}", type_name(v))))?
                as usize,
        ),
    };
    let max_depth = match input.get("max_depth") {
        None => 3usize,
        Some(v) if v.is_null() => return Err(err("max_depth: null not allowed")),
        Some(v) => match integral_u64(v) {
            Some(d) if d <= 1_000_000 => d as usize,
            _ => return Err(err("max_depth: integer 0..=1000000 required")),
        },
    };
    let positives_raw: Vec<(u64, u64)> = if op == "evaluate" {
        let pos_v = req_field(input, "positives")?;
        let arr = pos_v.as_array().ok_or_else(|| {
            err(format!(
                "positives: array required, got {}",
                type_name(pos_v)
            ))
        })?;
        if arr.len() > 1_000_000 {
            return Err(err("positives: at most 1000000"));
        }
        let mut out = Vec::with_capacity(arr.len());
        for (pi, p) in arr.iter().enumerate() {
            let a = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                err(format!(
                    "positives[{pi}]: [file,dep] required, got {}",
                    type_name(p)
                ))
            })?;
            match (integral_u64(&a[0]), integral_u64(&a[1])) {
                (Some(x), Some(y)) => out.push((x, y)),
                _ => {
                    return Err(err(format!(
                        "positives[{pi}]: integer node ids required, got [{}, {}]",
                        type_name(&a[0]),
                        type_name(&a[1])
                    )))
                }
            }
        }
        out
    } else {
        Vec::new()
    };
    let (n, edges, node_types, files) = three_hop_input(input)?;
    let pairs = undirected_pairs(&edges);
    let adj = build_adj(n, &pairs);
    match op {
        "candidates" => {
            let cands =
                generate_candidates_budgeted(&adj, &node_types, &files, CANDIDATE_WORK_BUDGET)?;
            Ok(
                serde_json::json!({"n_candidates": cands.len(), "n_files": files.len(),
                "top_l3_norm": top_by(&cands, score_l3_norm, top_k),
                "top_l3_ra": top_by(&cands, score_l3_ra, top_k),
                "top_katz3": top_by(&cands, score_katz3, top_k),
                "top_raw_l3": top_by(&cands, score_raw_l3, top_k)}),
            )
        }
        "evaluate" => {
            let mut positives: HashSet<(u32, u32)> = HashSet::new();
            for (x, y) in positives_raw {
                if (x as usize) < n && (y as usize) < n {
                    positives.insert((x as u32, y as u32));
                } else {
                    return Err(err("positive must be node ids in range"));
                }
            }
            let cands =
                generate_candidates_budgeted(&adj, &node_types, &files, CANDIDATE_WORK_BUDGET)?;
            // AUC is undefined without both classes; reject rather than
            // emitting NaN (serialized as JSON null).
            let n_pos_in = cands
                .iter()
                .filter(|c| positives.contains(&(c.file, c.dep)))
                .count();
            if n_pos_in == 0 || n_pos_in == cands.len() {
                return Err(err(
                    "evaluate: AUC undefined (need positives and negatives among candidates)",
                ));
            }
            let models: [(&str, fn(&ScoredCandidate) -> f64); 4] = [
                ("l3-norm", score_l3_norm),
                ("l3-ra", score_l3_ra),
                ("katz3", score_katz3),
                ("raw-l3", score_raw_l3),
            ];
            let mut evals = Vec::new();
            for (name, score) in models {
                let (p100, _) = rank_precision_recall(&cands, &positives, score, 100);
                let (p1000, _) = rank_precision_recall(&cands, &positives, score, 1000);
                let (p10000, r10000) = rank_precision_recall(&cands, &positives, score, 10000);
                let pos: Vec<f64> = cands
                    .iter()
                    .filter(|c| positives.contains(&(c.file, c.dep)))
                    .map(score)
                    .collect();
                let neg: Vec<f64> = cands
                    .iter()
                    .filter(|c| !positives.contains(&(c.file, c.dep)))
                    .map(score)
                    .collect();
                evals.push(serde_json::json!({"model": name,
                    "auc": auc_mann_whitney(&pos, &neg),
                    "precision_at_100": p100, "precision_at_1000": p1000,
                    "precision_at_10000": p10000, "recall_at_10000": r10000,
                    "n_positives_in_candidates": pos.len()}));
            }
            Ok(serde_json::json!({"n_candidates": cands.len(),
                "n_positives": positives.len(), "models": evals}))
        }
        "distances" => {
            let src = src.ok_or_else(|| err("src required"))?;
            if src >= n {
                return Err(err("src out of range"));
            }
            let dist = bfs_distances(&adj, src, max_depth);
            let mut hist = std::collections::BTreeMap::new();
            for &d in &dist {
                *hist.entry(d).or_insert(0usize) += 1;
            }
            Ok(serde_json::json!({"src": src, "max_depth": max_depth,
                "distances": dist, "histogram": hist}))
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
        name: "3hop".to_string(),
        codon: "t3".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference 3-hop link prediction organelle (inventory A24-A28)".to_string(),
        contracts: vec![
            Contract {
                op: "candidates".to_string(),
                description:
                    "A24-A28 3-hop candidates scored L3-norm/L3-RA/Katz-3/raw; top_k optional"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges","node_types"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"description":"handler-enforced: [a,b] or [a,b,pred], pred integer 0..=5, endpoints < n","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":64}},"files":{"type":"array","maxItems":1000000,"description":"handler-enforced: unique node ids < n (duplicates deduplicated)","items":{"type":"integer","minimum":0}},"top_k":{"type":"integer","minimum":1,"maximum":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "evaluate".to_string(),
                description: "Precision/recall@k + AUC per 3-hop model vs supplied positives"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges","node_types","positives"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"description":"handler-enforced: [a,b] or [a,b,pred], pred integer 0..=5, endpoints < n","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":64}},"files":{"type":"array","maxItems":1000000,"description":"handler-enforced: unique node ids < n (duplicates deduplicated)","items":{"type":"integer","minimum":0}},"positives":{"type":"array","maxItems":1000000,"description":"handler-enforced: [file,dep] node ids < n","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "distances".to_string(),
                description: "A28 BFS distances from src, max_depth optional (default 3)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges","node_types","src"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"description":"handler-enforced: [a,b] or [a,b,pred], pred integer 0..=5, endpoints < n","items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":64}},"src":{"type":"integer","minimum":0},"max_depth":{"type":"integer","minimum":0,"maximum":1000000}}}),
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
