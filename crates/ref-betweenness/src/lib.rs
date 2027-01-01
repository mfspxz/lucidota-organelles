//! ref-betweenness (codon `bw`) — A04 RK-sampled Brandes, verbatim w1/src/betweenness.rs:1-104 + rng.rs; Graph shim only. ReadOnly, Proven.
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
        // Wave147: pub accessor panicked on out-of-range node.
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
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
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
    // Optional metadata, when present, is strict: it was silently
    // defaulted/truncated/coerced (mistyped entries, 256 -> 0, short
    // arrays padded) even though it does not affect scores.
    let types: Vec<u8> = match input.get("node_types") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("node_types must be an array, got {}", shape(v))))?;
            if a.len() != n {
                return Err(err("node_types length must equal n"));
            }
            a.iter()
                .enumerate()
                .map(|(i, x)| {
                    x.as_u64()
                        .filter(|t| *t <= 255)
                        .map(|t| t as u8)
                        .ok_or_else(|| {
                            err(format!(
                                "node_types[{i}] must be an integer in 0..=255, got {}",
                                shape(x)
                            ))
                        })
                })
                .collect::<Result<_, _>>()?
        }
    };
    let ids: Vec<String> = match input.get("node_ids") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err(format!("node_ids must be an array, got {}", shape(v))))?;
            if a.len() != n {
                return Err(err("node_ids length must equal n"));
            }
            if a.iter()
                .filter_map(|x| x.as_str())
                .map(|t| t.chars().count())
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("node_ids identity chars exceed 1000000"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for (i, x) in a.iter().enumerate() {
                let s = x.as_str().ok_or_else(|| {
                    err(format!("node_ids[{i}] must be a string, got {}", shape(x)))
                })?;
                if s.trim().is_empty()
                    || s.trim() != s
                    || s.chars().count() > 4096
                    || s.chars().any(invisible)
                    || !seen.insert(s.to_string())
                {
                    return Err(err(
                        "node_ids must be unique, non-blank, unpadded, <=4096 chars, no controls",
                    ));
                }
                out.push(s.to_string());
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
                .ok_or_else(|| err(format!("type_names must be an array, got {}", shape(v))))?;
            if a.is_empty() {
                // Wave147: supplied empty type_names silently named
                // every type "?" (bridges already rejected it).
                return Err(err("type_names must be non-empty when supplied"));
            }
            if a.len() > 100_000 {
                return Err(err("type_names exceeds 100000 entries"));
            }
            if a.iter()
                .filter_map(|x| x.as_str())
                .map(|t| t.chars().count())
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("type_names identity chars exceed 1000000"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for (i, x) in a.iter().enumerate() {
                let s = x.as_str().ok_or_else(|| {
                    err(format!(
                        "type_names[{i}] must be a string, got {}",
                        shape(x)
                    ))
                })?;
                if s.trim().is_empty()
                    || s.trim() != s
                    || s.chars().count() > 4096
                    || s.chars().any(invisible)
                    || !seen.insert(s.to_string())
                {
                    return Err(err(
                        "type_names must be unique, non-blank, unpadded, <=4096 chars, no controls",
                    ));
                }
                out.push(s.to_string());
            }
            out
        }
    };
    // Wave113: node_types beyond the supplied type_names silently
    // named "?" (only when both are supplied; absent type_names keeps
    // the pinned default).
    if input.get("type_names").is_some() && types.iter().any(|t| (*t as usize) >= type_names.len())
    {
        return Err(err("node_types entries must index type_names"));
    }
    let edges_v = field(input, "edges")?;
    let edge_arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
    if edge_arr.len() > 100_000 {
        return Err(err("edges exceeds 100000 entries"));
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
                    "edges[{ei}][2] must be an integer in 0..=255, got {}",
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
// Verbatim-port shim kept for parity with sibling ref-* crates; unused here.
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
// Approximate betweenness centrality (R1 §1.1, R1 §7.1 step 3).
//
// Brandes' algorithm run from a sampled set of source vertices, with the
// Riondato–Kornaropoulos (RK) sample-size bound:
//   r = ceil((c / eps^2) * (log2(V) + ln(1/delta))),  c = 0.5
// using log2(V) as the (loose, documented) stand-in for the vertex-diameter
// term. Scores are scaled by V/r and halved for the undirected graph.
// Sources are drawn with the seeded deterministic RNG, so the run is
// reproducible. Exact betweenness is never attempted on the full graph.

pub const EPSILON: f64 = 0.1;
pub const DELTA: f64 = 0.1;

pub struct BetweennessResult {
    pub scores: Vec<f64>,
    pub n_sources: usize,
    pub epsilon: f64,
    pub delta: f64,
    /// Wall-clock seconds for the sampling loop.
    pub seconds: f64,
}

pub fn rk_sample_size(n_nodes: usize, epsilon: f64, delta: f64) -> usize {
    let c = 0.5;
    let log_term = (n_nodes as f64).log2() - delta.ln();
    ((c / (epsilon * epsilon)) * log_term).ceil() as usize
}

/// Brandes accumulation from a single source on the undirected graph.
/// `delta` accumulates per-source dependencies into `scores` (unscaled).
fn brandes_from_source(g: &Graph, s: usize, scores: &mut [f64]) {
    let n = g.n_nodes();
    let mut dist = vec![-1i64; n];
    // Wave113: path counts double per layer in layered graphs and
    // sigma overflowed to inf (~1024 layers), zeroing dependency
    // propagation. Track log-sigma; ratios exp(log_v - log_w) <= 1.
    let mut log_sigma = vec![f64::NEG_INFINITY; n];
    let mut pred: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut stack: Vec<u32> = Vec::new();
    let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();

    dist[s] = 0;
    log_sigma[s] = 0.0;
    queue.push_back(s as u32);
    while let Some(v) = queue.pop_front() {
        stack.push(v);
        let dv = dist[v as usize];
        for &w in &g.und_simple[v as usize] {
            let wi = w as usize;
            if dist[wi] < 0 {
                dist[wi] = dv + 1;
                queue.push_back(w);
            }
            if dist[wi] == dv + 1 {
                let lv = log_sigma[v as usize];
                log_sigma[wi] = if log_sigma[wi] == f64::NEG_INFINITY {
                    lv
                } else {
                    let (hi, lo) = if log_sigma[wi] > lv {
                        (log_sigma[wi], lv)
                    } else {
                        (lv, log_sigma[wi])
                    };
                    hi + (lo - hi).exp().ln_1p()
                };
                pred[wi].push(v);
            }
        }
    }
    let mut delta = vec![0f64; n];
    while let Some(w) = stack.pop() {
        let wi = w as usize;
        for &v in &pred[wi] {
            delta[v as usize] += (log_sigma[v as usize] - log_sigma[wi]).exp() * (1.0 + delta[wi]);
        }
        if wi != s {
            scores[wi] += delta[wi];
        }
    }
}

pub fn approx_betweenness(g: &Graph, epsilon: f64, delta: f64, seed: u64) -> BetweennessResult {
    let n = g.n_nodes();
    let r = rk_sample_size(n, epsilon, delta);
    let t0 = std::time::Instant::now();
    let mut rng = Rng::new(seed);
    // Sample sources only from nodes with degree > 0 (isolated sources
    // contribute nothing).
    let candidates: Vec<usize> = (0..n).filter(|&v| g.und_degree(v) > 0).collect();
    let mut scores = vec![0f64; n];
    let mut idx: Vec<usize> = (0..candidates.len()).collect();
    rng.shuffle(&mut idx);
    let take = r.min(idx.len());
    for &i in idx.iter().take(take) {
        brandes_from_source(g, candidates[i], &mut scores);
    }
    // Scale: (|V'| / r) for sampling sources uniformly from the
    // non-isolated set V' (isolated sources contribute exactly 0, so
    // sampling from V' with |V'|/r is the unbiased estimator), /2 for
    // undirected double-counting.
    // take == 0 (no candidates, or epsilon so large r == 0): scores
    // stay zero; was 0/0 = NaN serialized as JSON null.
    let scale = if take == 0 {
        0.0
    } else {
        (candidates.len() as f64 / take as f64) / 2.0
    };
    for s in scores.iter_mut() {
        *s *= scale;
    }
    BetweennessResult {
        scores,
        n_sources: take,
        epsilon,
        delta,
        seconds: t0.elapsed().as_secs_f64(),
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "betweenness" => {
            check_fields(
                input,
                &[
                    "n",
                    "edges",
                    "node_types",
                    "node_ids",
                    "type_names",
                    "epsilon",
                    "delta",
                    "seed",
                ],
            )?;
            let opt_num = |key: &str, default: f64| -> Result<f64, OrganelleError> {
                match input.get(key) {
                    None => Ok(default),
                    Some(v) => exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!("{key} must be a finite number, got {}", shape(v)))
                    }),
                }
            };
            let eps = opt_num("epsilon", EPSILON)?;
            let delta = opt_num("delta", DELTA)?;
            if !(eps > 0.0 && delta > 0.0 && delta < 1.0) {
                return Err(err("epsilon>0, 0<delta<1"));
            }
            let seed = match input.get("seed") {
                None => 0x5EED,
                Some(v) => v.as_u64().ok_or_else(|| {
                    err(format!(
                        "seed must be a non-negative integer, got {}",
                        shape(v)
                    ))
                })?,
            };
            let g = graph_from_input(input)?;
            // Brandes work cap: sources x (n + edges).
            let candidates = (0..g.n_nodes()).filter(|&v| g.und_degree(v) > 0).count();
            let take = rk_sample_size(g.n_nodes(), eps, delta).min(candidates);
            let work = take.saturating_mul(g.n_nodes() + g.edges.len());
            if work > 10_000_000 {
                return Err(err("betweenness work exceeds 10000000"));
            }
            let r = approx_betweenness(&g, eps, delta, seed);
            let mut top: Vec<(usize, f64)> = r.scores.iter().copied().enumerate().collect();
            top.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.0.cmp(&b.0))
            });
            top.truncate(10);
            Ok(
                serde_json::json!({"scores": r.scores, "n_sources": r.n_sources,
                "epsilon": r.epsilon, "delta": r.delta,
                "top_k": top.iter().map(|(n, s)| serde_json::json!({"node": n, "score": s})).collect::<Vec<_>>()}),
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
        name: "betweenness".to_string(),
        codon: "bw".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference approximate betweenness organelle (inventory A04)".to_string(),
        contracts: vec![Contract {
            op: "betweenness".to_string(),
            description: "RK-sampled Brandes betweenness, undirected; epsilon > 0 exclusive; delta in (0,1) exclusive; seed default 24301; canonical unique node_ids identity; 10000000 work cap"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":3,"items":{"type":"integer","minimum":0}}},"node_types":{"type":"array","maxItems":1000000,"items":{"type":"integer","minimum":0,"maximum":255}},"node_ids":{"type":"array","maxItems":1000000,"items":{"type":"string","maxLength":4096}},"type_names":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"epsilon":{"type":"number","minimum":0,"default":0.1},"delta":{"type":"number","minimum":0,"maximum":1,"default":0.1},"seed":{"type":"integer","minimum":0,"default":24301}}}),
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
