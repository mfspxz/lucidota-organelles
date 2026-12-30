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
            if dist[vi] == -1 {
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

pub fn generate_candidates(
    imp_adj: &[Vec<u32>],
    node_types: &[String],
    files: &[u32],
) -> Vec<ScoredCandidate> {
    let mut acc: HashMap<(u32, u32), (u32, f64, f64)> = HashMap::new();
    for &f in files {
        let fi = f as usize;
        if fi >= imp_adj.len() {
            continue;
        }
        let nf = &imp_adj[fi];
        for &a in nf {
            let ai = a as usize;
            if ai >= node_types.len() || node_types[ai] != "dependency" {
                continue;
            }
            let na = &imp_adj[ai];
            for &b in na {
                let bi = b as usize;
                if bi >= node_types.len() || node_types[bi] != "file" {
                    continue;
                }
                if b == f {
                    continue;
                }
                let nb = &imp_adj[bi];
                for &d in nb {
                    let di = d as usize;
                    if di >= node_types.len() || node_types[di] != "dependency" {
                        continue;
                    }
                    if nf.binary_search(&d).is_ok() {
                        continue;
                    }
                    let deg_a = na.len();
                    let deg_b = nb.len();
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
    out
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
    let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let node_types = str_list(&input["node_types"])?;
    if node_types.len() != n {
        return Err(err("node_types length must equal n"));
    }
    if node_types.iter().any(|t| t.len() > 64) {
        return Err(err("node_types[]: at most 64 bytes"));
    }
    if input["edges"].as_array().map(|a| a.len()).unwrap_or(0) > 1_000_000 {
        return Err(err("edges: at most 1000000"));
    }
    let mut edges = Vec::new();
    for e in input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?
    {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| err("edge must be [a,b] or [a,b,pred]"))?;
        match (a[0].as_u64(), a[1].as_u64()) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x != y {
                    // Absent pred defaults to 4 (imports); a present pred
                    // must be an in-range predicate id, never truncated
                    // or silently defaulted.
                    let pred = if a.len() == 3 {
                        match a[2].as_u64() {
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
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for f in a {
                match f.as_u64() {
                    // Duplicates deduplicated: a repeated file must not
                    // double-count its 3-hop paths.
                    Some(x) if (x as usize) < n => {
                        if seen.insert(x as u32) {
                            out.push(x as u32);
                        }
                    }
                    _ => return Err(err("files[]: integer node id in range required")),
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
    if !matches!(op, "candidates" | "evaluate" | "distances") {
        return Err(OrganelleError::not_found(format!("unknown op {op}")));
    }
    let (n, edges, node_types, files) = three_hop_input(input)?;
    let pairs = undirected_pairs(&edges);
    let adj = build_adj(n, &pairs);
    match op {
        "candidates" => {
            let cands = generate_candidates(&adj, &node_types, &files);
            let k = match input.get("top_k") {
                None => 10usize,
                Some(v) => match v.as_u64() {
                    Some(k) if (1..=10_000).contains(&k) => k as usize,
                    _ => return Err(err("top_k: integer 1..=10000 required")),
                },
            };
            Ok(
                serde_json::json!({"n_candidates": cands.len(), "n_files": files.len(),
                "top_l3_norm": top_by(&cands, score_l3_norm, k),
                "top_l3_ra": top_by(&cands, score_l3_ra, k),
                "top_katz3": top_by(&cands, score_katz3, k),
                "top_raw_l3": top_by(&cands, score_raw_l3, k)}),
            )
        }
        "evaluate" => {
            let cands = generate_candidates(&adj, &node_types, &files);
            let mut positives: HashSet<(u32, u32)> = HashSet::new();
            for p in input["positives"]
                .as_array()
                .ok_or_else(|| err("positives required"))?
            {
                let a = p
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| err("positive [file,dep]"))?;
                match (a[0].as_u64(), a[1].as_u64()) {
                    (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                        positives.insert((x as u32, y as u32));
                    }
                    _ => return Err(err("positive must be node ids in range")),
                }
            }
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
            let src = input["src"].as_u64().ok_or_else(|| err("src required"))? as usize;
            if src >= n {
                return Err(err("src out of range"));
            }
            let max_depth = match input.get("max_depth") {
                None => 3usize,
                Some(v) => match v.as_u64() {
                    Some(d) if d <= 1_000_000 => d as usize,
                    _ => return Err(err("max_depth: integer 0..=1000000 required")),
                },
            };
            let dist = bfs_distances(&adj, src, max_depth);
            let mut hist = std::collections::BTreeMap::new();
            for &d in &dist {
                *hist.entry(d).or_insert(0usize) += 1;
            }
            Ok(serde_json::json!({"src": src, "max_depth": max_depth,
                "distances": dist, "histogram": hist}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["n","edges","node_types"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "evaluate".to_string(),
                description: "Precision/recall@k + AUC per 3-hop model vs supplied positives"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["n","edges","node_types","positives"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "distances".to_string(),
                description: "A28 BFS distances from src, max_depth optional (default 3)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["n","edges","node_types","src"]}),
                mutation_class: None,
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
