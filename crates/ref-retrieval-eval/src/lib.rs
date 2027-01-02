//! ref-retrieval-eval (codon `re`) — A18 brute-force cosine self-retrieval + exact tie probe (ModelIndex top_n/tie_stats verbatim w4-retrieval.rs:234-308, rayon par-iter -> sequential iter, same math/order) + A19 known-item eval harness summarize verbatim w4-retrieval.rs:416-468 + rank.rs:58-134 (rank_of_answer/distinct/HitSummary); RRF/dedup composed from ref-rank-fusion (rf), not re-ported. DB/FTS replaced by supplied ranked lists + vectors (rows L2-normalized at input, as at DB load). ReadOnly, Proven.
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

/// Wave152: extended invisible set (variation selectors incl.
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
/// Wave152: name the actual JSON shape; missing vs null vs mistyped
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

fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| exact_f64(x).ok_or_else(|| err("finite numbers required")))
        .collect()
}

fn invisible(c: char) -> bool {
    is_invisible(c)
}

fn clean_identity(t: &str) -> bool {
    !t.trim().is_empty() && t.trim() == t && t.chars().count() <= 4096 && !t.chars().any(invisible)
}
use std::collections::{HashMap, HashSet};
const RRF_K: f64 = 60.0;
const TOP_N: usize = 50;
#[allow(dead_code)] // verbatim port constant; keep depth is caller-supplied here
const VEC_RAW_KEEP: usize = 200;
const TIE_EPS: f32 = 1e-6;
#[derive(Serialize, Default, Clone)]
struct QueryResult {
    query_id: String,
    chunk_id: String,
    model: String,
    rank_fts_phrase: Option<usize>,
    rank_fts_term: Option<usize>,
    rank_vector_raw: Option<usize>,
    rank_vector_dedup: Option<usize>,
    rank_rrf_raw: Option<usize>,
    rank_rrf_dedup: Option<usize>,
    oracle_in_pool: bool,
    vector_top10_distinct_texts: usize,
    vector_top50_distinct_texts: usize,
}
#[derive(Serialize)]
struct EvalSummary {
    fts_phrase: HitSummary,
    fts_term: HitSummary,
    vector_raw: HitSummary,
    vector_dedup: HitSummary,
    rrf_raw: HitSummary,
    rrf_dedup: HitSummary,
    oracle_hit_at_10: f64,
    reranker_gap_points: f64,
    headroom_rate: f64,
    mean_vector_top10_distinct: f64,
    mean_vector_top50_distinct: f64,
}

#[derive(Serialize)]
struct EvalBlock {
    name: String,
    eval_seed: String,
    n_queries: usize,
    per_query: Vec<QueryResult>,
    summary: EvalSummary,
}
#[allow(dead_code)] // model/sha retained from verbatim port; supplied-input path does not read them
struct ModelIndex {
    model: String,
    dim: usize,
    ids: Vec<String>,
    sha: Vec<String>,
    data: Vec<f32>,
}

impl ModelIndex {
    fn get(&self, i: usize) -> &[f32] {
        let s = i * self.dim;
        &self.data[s..s + self.dim]
    }

    fn top_n(&self, qi: usize, keep: usize) -> Vec<(usize, f32)> {
        let q = self.get(qi);
        let dim = self.dim;
        let mut scored: Vec<(usize, f32)> = (0..self.ids.len())
            .map(|i| {
                let v = self.get(i);
                let mut dot = 0f32;
                for d in 0..dim {
                    dot += q[d] * v[d];
                }
                (i, dot)
            })
            .collect();
        let k = keep.min(scored.len());
        // Total order incl. id: score-only select_nth retained an
        // arbitrary tied row at the keep boundary.
        scored.select_nth_unstable_by(k.saturating_sub(1), |a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| self.ids[a.0].cmp(&self.ids[b.0]))
        });
        scored.truncate(k);
        scored.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| self.ids[a.0].cmp(&self.ids[b.0]))
        });
        scored
    }

    /// Exact tie statistics for the self-query at row `qi`: the number of
    /// rows at cosine >= 1 - TIE_EPS (the sim-1.0 tie group, self
    /// included) and the self chunk's rank within the tie under
    /// deterministic id-ascending tie-breaking (= 1 + #tie members with
    /// a smaller chunk id). One full parallel pass; no top-N truncation,
    /// so tie groups larger than any kept depth are still exact.
    fn tie_stats(&self, qi: usize) -> (usize, usize) {
        let q = self.get(qi);
        let dim = self.dim;
        // Anchor the tie threshold to the self dot product (not to 1.0):
        // after f32 normalization the self dot is 1.0 ± ~1e-7, and
        // identical blobs score exactly the self dot. This guarantees the
        // self row is always in its own tie group.
        let self_dot: f32 = q.iter().map(|x| x * x).sum();
        let threshold = self_dot - TIE_EPS;
        let self_id = &self.ids[qi];
        let (tie_n, smaller_n) = (0..self.ids.len())
            .map(|i| {
                let v = self.get(i);
                let mut dot = 0f32;
                for d in 0..dim {
                    dot += q[d] * v[d];
                }
                if dot >= threshold {
                    (1usize, usize::from(self.ids[i] < *self_id))
                } else {
                    (0, 0)
                }
            })
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        (tie_n, smaller_n + 1)
    }
}
/// 1-based rank of the first answer-set member in a ranking, or None.
pub fn rank_of_answer(ranking: &[String], answers: &HashSet<String>) -> Option<usize> {
    ranking
        .iter()
        .position(|id| answers.contains(id))
        .map(|i| i + 1)
}

/// Number of distinct groups represented in the first `n` ranks.
pub fn distinct_in_top<F>(ranking: &[String], n: usize, group_of: F) -> usize
where
    F: Fn(&str) -> String,
{
    ranking
        .iter()
        .take(n)
        .map(|id| group_of(id))
        .collect::<HashSet<_>>()
        .len()
}

/// Aggregate hit-rate summary over per-query ranks.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct HitSummary {
    pub n: usize,
    pub hit_at_1: usize,
    pub hit_at_5: usize,
    pub hit_at_10: usize,
    pub hit_at_50: usize,
    pub mrr: f64,
    /// Mean rank of the answer among hits (None if no hits).
    pub mean_hit_rank: Option<f64>,
}

impl HitSummary {
    pub fn from_ranks(ranks: &[Option<usize>]) -> Self {
        let n = ranks.len();
        let mut s = HitSummary {
            n,
            ..Default::default()
        };
        let mut rr_sum = 0.0;
        let mut hit_ranks: Vec<f64> = Vec::new();
        for r in ranks.iter().flatten() {
            let r = *r;
            if r == 0 {
                continue;
            }
            if r <= 1 {
                s.hit_at_1 += 1;
            }
            if r <= 5 {
                s.hit_at_5 += 1;
            }
            if r <= 10 {
                s.hit_at_10 += 1;
            }
            if r <= 50 {
                s.hit_at_50 += 1;
            }
            rr_sum += 1.0 / r as f64;
            hit_ranks.push(r as f64);
        }
        s.mrr = if n > 0 { rr_sum / n as f64 } else { 0.0 };
        s.mean_hit_rank = if hit_ranks.is_empty() {
            None
        } else {
            Some(hit_ranks.iter().sum::<f64>() / hit_ranks.len() as f64)
        };
        s
    }

    pub fn rate_at_10(&self) -> f64 {
        if self.n == 0 {
            0.0
        } else {
            self.hit_at_10 as f64 / self.n as f64
        }
    }
}
fn summarize(name: &str, seed: &str, per_query: Vec<QueryResult>) -> EvalBlock {
    let ranks = |f: fn(&QueryResult) -> Option<usize>| -> Vec<Option<usize>> {
        per_query.iter().map(f).collect()
    };
    let s_phrase = HitSummary::from_ranks(&ranks(|r| r.rank_fts_phrase));
    let s_term = HitSummary::from_ranks(&ranks(|r| r.rank_fts_term));
    let s_vraw = HitSummary::from_ranks(&ranks(|r| r.rank_vector_raw));
    let s_vdedup = HitSummary::from_ranks(&ranks(|r| r.rank_vector_dedup));
    let s_rrf_raw = HitSummary::from_ranks(&ranks(|r| r.rank_rrf_raw));
    let s_rrf_dedup = HitSummary::from_ranks(&ranks(|r| r.rank_rrf_dedup));
    let n = per_query.len() as f64;
    let oracle_rate = per_query.iter().filter(|r| r.oracle_in_pool).count() as f64 / n.max(1.0);
    let headroom = per_query
        .iter()
        .filter(|r| r.oracle_in_pool && r.rank_rrf_dedup.map(|rk| rk > 10).unwrap_or(true))
        .count() as f64
        / n.max(1.0);
    let mean_top10_distinct = per_query
        .iter()
        .map(|r| r.vector_top10_distinct_texts as f64)
        .sum::<f64>()
        / n.max(1.0);
    let mean_top50_distinct = per_query
        .iter()
        .map(|r| r.vector_top50_distinct_texts as f64)
        .sum::<f64>()
        / n.max(1.0);
    EvalBlock {
        name: name.to_string(),
        eval_seed: seed.to_string(),
        n_queries: per_query.len(),
        per_query,
        summary: EvalSummary {
            fts_phrase: s_phrase,
            fts_term: s_term,
            vector_raw: s_vraw,
            vector_dedup: s_vdedup,
            rrf_raw: s_rrf_raw,
            rrf_dedup: s_rrf_dedup.clone(),
            oracle_hit_at_10: oracle_rate,
            reranker_gap_points: (oracle_rate - s_rrf_dedup.rate_at_10()) * 100.0,
            headroom_rate: headroom,
            mean_vector_top10_distinct: mean_top10_distinct,
            mean_vector_top50_distinct: mean_top50_distinct,
        },
    }
}

#[allow(dead_code)] // verbatim port helper; not on the supplied-input path
fn median_usize(mut v: Vec<usize>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_unstable();
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m] as f64
    } else {
        (v[m - 1] + v[m]) as f64 / 2.0
    }
}

#[allow(dead_code)]
fn id_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    id_list_named(v, "ids")
}
fn id_list_named(v: &Value, ctx: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{ctx} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("id list capped at 100000"));
    }
    // Borrowed identity budget before cloning any id string.
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    for (i, x) in a.iter().enumerate() {
        let id = x.as_str().filter(|t| clean_identity(t)).ok_or_else(|| {
            err(format!(
                "{ctx}[{i}] must be a non-blank unpadded string, got {}",
                shape(x)
            ))
        })?;
        total = total.saturating_add(id.chars().count());
        if total > 1_000_000 {
            return Err(err("id list total chars exceeds 1000000"));
        }
        if !seen.insert(id) {
            return Err(err("ids must be unique within a list"));
        }
    }
    Ok(a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
}
fn opt_id_list(q: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    match q.get(key) {
        None => Ok(Vec::new()),
        Some(v) => id_list_named(v, key),
    }
}
fn opt_name(input: &Value, key: &str, default: &str) -> Result<String, OrganelleError> {
    match input.get(key) {
        None => Ok(default.to_string()),
        Some(v) => v
            .as_str()
            .filter(|t| clean_identity(t))
            .map(String::from)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be a non-blank unpadded string, got {}",
                    shape(v)
                ))
            }),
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "self_retrieval" => {
            check_fields(
                input,
                &["ids", "vectors", "query_index", "query_id", "keep", "model"],
            )?;
            // Optionals first (type/shape; range/existence after ids):
            // mistyped keep/model/query selector were masked by bad ids.
            let keep = match input.get("keep") {
                None => TOP_N,
                Some(v) => v
                    .as_u64()
                    .filter(|k| (1..=100_000).contains(k))
                    .ok_or_else(|| {
                        err(format!(
                            "keep must be an integer in [1,100000], got {}",
                            shape(v)
                        ))
                    })? as usize,
            };
            let model = opt_name(input, "model", "supplied")?;
            if let Some(v) = input.get("query_index") {
                v.as_u64().ok_or_else(|| {
                    err(format!(
                        "query_index must be an in-range integer, got {}",
                        shape(v)
                    ))
                })?;
            }
            if let Some(v) = input.get("query_id") {
                v.as_str()
                    .filter(|t| clean_identity(t))
                    .ok_or_else(|| err(format!("query_id must be a string, got {}", shape(v))))?;
            }
            let ids = id_list_named(field(input, "ids")?, "ids")?;
            let rows = field(input, "vectors")?.as_array().ok_or_else(|| {
                err(format!(
                    "vectors must be an array, got {}",
                    shape(&input["vectors"])
                ))
            })?;
            if rows.len() != ids.len() || ids.is_empty() {
                return Err(err("ids/vectors length mismatch"));
            }
            for (ri, r) in rows.iter().enumerate() {
                if !r.is_array() {
                    return Err(err(format!(
                        "vectors[{ri}] must be an array, got {}",
                        shape(r)
                    )));
                }
            }
            let dim = rows[0].as_array().map(|a| a.len()).unwrap_or(0);
            if dim == 0 {
                return Err(err("vectors must be non-empty"));
            }
            if ids.len().saturating_mul(dim) > 10_000_000 {
                return Err(err("vector elements capped at 10000000"));
            }
            let mut data: Vec<f32> = Vec::with_capacity(ids.len() * dim);
            for (ri, r) in rows.iter().enumerate() {
                // Borrowed shape check before converting the row.
                match r.as_array() {
                    Some(a) if a.len() == dim => {}
                    Some(_) => return Err(err("ragged vectors")),
                    None => {
                        return Err(err(format!(
                            "vectors[{ri}] must be an array, got {}",
                            shape(r)
                        )))
                    }
                }
                let v: Vec<f64> = r
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .map(|(ci, x)| {
                        exact_f64(x).ok_or_else(|| {
                            err(format!(
                                "vectors[{ri}][{ci}] must be a finite number, got {}",
                                shape(x)
                            ))
                        })
                    })
                    .collect::<Result<_, OrganelleError>>()?;
                // Scaled norm: unscaled squares overflow at 1e308 and
                // underflow at 1e-308, silently zeroing the row.
                let scale = v.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
                if scale == 0.0 {
                    return Err(err("zero vector"));
                }
                let norm = v
                    .iter()
                    .map(|x| (x / scale) * (x / scale))
                    .sum::<f64>()
                    .sqrt();
                data.extend(v.iter().map(|x| ((x / scale) / norm) as f32));
            }
            let qi_by_index = match input.get("query_index") {
                None => None,
                Some(v) => Some(
                    v.as_u64()
                        .filter(|i| (*i as usize) < ids.len())
                        .ok_or_else(|| err("query_index must be an in-range integer"))?
                        as usize,
                ),
            };
            let qi_by_id = match input.get("query_id") {
                None => None,
                Some(v) => {
                    let q = v.as_str().ok_or_else(|| err("query_id must be a string"))?;
                    Some(
                        ids.iter()
                            .position(|id| id == q)
                            .ok_or_else(|| err("query_id not in ids"))?,
                    )
                }
            };
            let qi = match (qi_by_index, qi_by_id) {
                (Some(a), Some(b)) if a != b => {
                    return Err(err("query_index and query_id disagree"))
                }
                (Some(a), _) => a,
                (None, Some(b)) => b,
                (None, None) => return Err(err("query_index or query_id required")),
            };
            let index = ModelIndex {
                model,
                dim,
                ids: ids.clone(),
                sha: vec![String::new(); ids.len()],
                data,
            };
            let top = index.top_n(qi, keep);
            let (tie_size, self_rank) = index.tie_stats(qi);
            Ok(
                serde_json::json!({"query_id": ids[qi], "dim": dim, "n_rows": ids.len(),
                "tie_size": tie_size, "self_rank_id_asc": self_rank,
                "top": top.iter().map(|(i, s)| serde_json::json!({"id": ids[*i], "cosine": if *s == 0.0 { 0.0f32 } else { *s }}))
                    .collect::<Vec<_>>()}),
            )
        }
        "eval" => {
            check_fields(input, &["queries", "groups", "name", "seed"])?;
            // Optionals/metadata first: mistyped name/seed/groups were
            // masked by malformed queries.
            let name = opt_name(input, "name", "supplied")?;
            let seed = opt_name(input, "seed", "supplied")?;
            let mut groups: HashMap<String, String> = HashMap::new();
            let mut identity_total = 0usize;
            if let Some(g) = input.get("groups") {
                let o = g
                    .as_object()
                    .ok_or_else(|| err(format!("groups must be an object, got {}", shape(g))))?;
                if o.len() > 100_000 {
                    return Err(err("groups capped at 100000"));
                }
                for (k, v) in o {
                    if !clean_identity(k) {
                        return Err(err("group keys must be non-blank unpadded"));
                    }
                    let val = v.as_str().filter(|t| clean_identity(t)).ok_or_else(|| {
                        err(format!(
                            "groups.{} must be a non-blank unpadded string, got {}",
                            echo(k),
                            shape(v)
                        ))
                    })?;
                    identity_total = identity_total
                        .saturating_add(k.chars().count())
                        .saturating_add(val.chars().count());
                    if identity_total > 1_000_000 {
                        return Err(err("eval identity total chars exceeds 1000000"));
                    }
                    groups.insert(k.clone(), val.to_string());
                }
            }
            let queries = field(input, "queries")?.as_array().ok_or_else(|| {
                err(format!(
                    "queries must be an array, got {}",
                    shape(&input["queries"])
                ))
            })?;
            if queries.is_empty() || queries.len() > 100_000 {
                return Err(err("queries must be 1..=100000"));
            }
            // Borrowed total budgets across the whole eval before any
            // list is cloned or fused.
            let mut entry_total = 0usize;
            for q in queries {
                for key in ["answer_ids", "fts_phrase", "fts_term", "vector_raw"] {
                    if let Some(a) = q.get(key).and_then(|v| v.as_array()) {
                        entry_total = entry_total.saturating_add(a.len());
                        for x in a {
                            if let Some(t) = x.as_str() {
                                identity_total = identity_total.saturating_add(t.chars().count());
                            }
                        }
                    }
                }
                for key in ["chunk_id", "query_id", "model"] {
                    if let Some(t) = q.get(key).and_then(|v| v.as_str()) {
                        identity_total = identity_total.saturating_add(t.chars().count());
                    }
                }
                if entry_total > 1_000_000 {
                    return Err(err("eval id entries capped at 1000000"));
                }
                if identity_total > 1_000_000 {
                    return Err(err("eval identity total chars exceeds 1000000"));
                }
            }
            let group_of = |id: &str| groups.get(id).cloned().unwrap_or_else(|| id.to_string());
            let mut per_query: Vec<QueryResult> = Vec::with_capacity(queries.len());
            let mut seen_query_ids = std::collections::HashSet::new();
            for (qi, q) in queries.iter().enumerate() {
                check_fields_named(
                    q,
                    &[
                        "chunk_id",
                        "answer_ids",
                        "fts_phrase",
                        "fts_term",
                        "vector_raw",
                        "query_id",
                        "model",
                    ],
                    &format!("queries[{qi}]"),
                )?;
                // Per-query optionals before required fields/lists.
                let query_id_opt = match q.get("query_id") {
                    None => None,
                    Some(_) => Some(opt_name(q, "query_id", "")?),
                };
                let model = opt_name(q, "model", "supplied")?;
                let chunk_v = field(q, "chunk_id")?;
                let chunk_id = chunk_v
                    .as_str()
                    .filter(|t| clean_identity(t))
                    .ok_or_else(|| {
                        err(format!(
                            "chunk_id must be a non-blank unpadded string, got {}",
                            shape(chunk_v)
                        ))
                    })?
                    .to_string();
                // Wave152: duplicate query_id (explicit, or via
                // chunk_id default) silently double-counted a query.
                let effective_qid = query_id_opt.clone().unwrap_or_else(|| chunk_id.clone());
                if !seen_query_ids.insert(effective_qid) {
                    return Err(err("query_id values must be duplicate-free (unique)"));
                }
                let answers: HashSet<String> =
                    id_list_named(field(q, "answer_ids")?, "answer_ids")?
                        .into_iter()
                        .collect();
                if answers.is_empty() {
                    return Err(err("answer_ids required per query"));
                }
                let fts_p = opt_id_list(q, "fts_phrase")?;
                let fts_t = opt_id_list(q, "fts_term")?;
                let vraw_ids = opt_id_list(q, "vector_raw")?;
                let vdedup = ref_rank_fusion::dedup_ranking(&vraw_ids, group_of);
                let vraw50: Vec<String> = vraw_ids.iter().take(TOP_N).cloned().collect();
                let vdedup50: Vec<String> = vdedup.iter().take(TOP_N).cloned().collect();
                // Fusion/pool depth is TOP_N for every list; FTS lists
                // were fused/pooled unbounded (oracle inflation).
                let fts_p50: Vec<String> = fts_p.iter().take(TOP_N).cloned().collect();
                let fts_t50: Vec<String> = fts_t.iter().take(TOP_N).cloned().collect();
                let fused_raw: Vec<String> =
                    ref_rank_fusion::rrf_fuse(&[fts_p50.clone(), fts_t50.clone(), vraw50], RRF_K)
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect();
                let fused_dedup: Vec<String> =
                    ref_rank_fusion::rrf_fuse(&[fts_p50, fts_t50, vdedup50], RRF_K)
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect();
                let mut pool: HashSet<String> = HashSet::new();
                pool.extend(fts_p.iter().take(TOP_N).cloned());
                pool.extend(fts_t.iter().take(TOP_N).cloned());
                pool.extend(vraw_ids.iter().take(TOP_N).cloned());
                per_query.push(QueryResult {
                    query_id: query_id_opt.unwrap_or_else(|| chunk_id.clone()),
                    chunk_id,
                    model,
                    rank_fts_phrase: rank_of_answer(&fts_p, &answers),
                    rank_fts_term: rank_of_answer(&fts_t, &answers),
                    rank_vector_raw: rank_of_answer(&vraw_ids, &answers),
                    rank_vector_dedup: rank_of_answer(&vdedup, &answers),
                    rank_rrf_raw: rank_of_answer(&fused_raw, &answers),
                    rank_rrf_dedup: rank_of_answer(&fused_dedup, &answers),
                    oracle_in_pool: pool.iter().any(|id| answers.contains(id)),
                    vector_top10_distinct_texts: distinct_in_top(&vraw_ids, 10, group_of),
                    vector_top50_distinct_texts: distinct_in_top(&vraw_ids, 50, group_of),
                });
            }
            let block = summarize(&name, &seed, per_query);
            Ok(serde_json::to_value(&block).unwrap())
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
        name: "retrieval-eval".to_string(), codon: "re".to_string(),
        version: "1.0.0".to_string(), description: "Reference retrieval eval organelle (inventory A18, A19); ids non-blank unpadded <=4096 no invisible/control; keep integer in [1, 100000]; query_id unique per eval; answer_ids non-empty per query".to_string(),
        contracts: vec![Contract { op: "self_retrieval".to_string(), description: "A18 brute-force cosine top-k + exact sim-1.0 tie stats for a self-query".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["ids","vectors"],"properties":{"ids":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096},"minItems":1,"maxItems":100000},"vectors":{"type":"array","items":{"type":"array","items":{"type":"number"},"minItems":1},"minItems":1,"maxItems":100000},"query_index":{"type":"integer","minimum":0},"query_id":{"type":"string","maxLength":4096},"keep":{"type":"integer","minimum":1,"maximum":100000,"default":50},"model":{"type":"string","minLength":1,"maxLength":4096,"default":"supplied"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "eval".to_string(), description: "A19 known-item eval: FTS phrase/term + vector + RRF ranks, oracle + reranker gap".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["queries"],"properties":{"queries":{"type":"array","items":{"type":"object"},"minItems":1,"maxItems":100000},"groups":{"type":"object","additionalProperties":{"type":"string","minLength":1,"maxLength":4096}},"name":{"type":"string","minLength":1,"maxLength":4096,"default":"supplied"},"seed":{"type":"string","minLength":1,"maxLength":4096,"default":"supplied"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
