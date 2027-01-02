//! ref-pagerank (codon `pr`) — inventory A01 PageRank + A02 Personalized PageRank.
//! Ported from pattern-analysis-10x/waves/w1/src/pagerank.rs:22-96
//! (`pagerank_teleport`/`pagerank`/`ppr`/`top_k`), proven there. Adaptation:
//! crate::graph::Graph replaced by explicit (n, edges) input; edges deduped+
//! sorted to match the original loader's deduped-edge semantics. Iteration,
//! damping, dangling-mass-via-teleport, tolerance unchanged. ReadOnly, Proven.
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

/// Wave155: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave155: name the actual JSON shape; missing vs null vs mistyped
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

pub const DAMPING: f64 = 0.85;
pub const TOL: f64 = 1e-8;
pub const MAX_ITERS: usize = 200;
#[derive(Debug, Clone)]
pub struct PageRankResult {
    pub scores: Vec<f64>,
    pub iters: usize,
    pub l1_delta: f64,
}

fn adjacency(n: usize, edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut e: Vec<(usize, usize)> = edges.to_vec();
    e.sort_unstable();
    e.dedup();
    let mut adj = vec![Vec::new(); n];
    for (s, t) in e {
        // direct-API guard: drop out-of-range edges instead of panicking
        // (handle_op still rejects them)
        if s < n && t < n {
            adj[s].push(t);
        }
    }
    adj
}
/// Power iteration with custom teleport (must sum to 1). Port of pagerank_teleport.
pub fn pagerank_teleport(
    n: usize,
    edges: &[(usize, usize)],
    teleport: &[f64],
    damping: f64,
) -> PageRankResult {
    let adj = adjacency(n, edges);
    // direct-API guards: damping clamped to [0,1] (non-finite -> default);
    // teleport resized to n, non-finite/negative entries zeroed, and
    // renormalized when it does not already sum to 1 (uniform if empty)
    let damping = if damping.is_finite() {
        damping.clamp(0.0, 1.0)
    } else {
        DAMPING
    };
    // Wave155: a teleport vector of the wrong length was silently
    // truncated / zero-padded, inventing a distribution the caller
    // never declared; malformed teleport falls back to uniform.
    let mut teleport: Vec<f64> = if teleport.len() != n {
        vec![1.0 / n as f64; n]
    } else {
        (0..n)
            .map(|i| match teleport.get(i) {
                Some(&x) if x.is_finite() && x > 0.0 => x,
                _ => 0.0,
            })
            .collect()
    };
    // Rescale by max before summing: [1.5e308, 7.5e307] sums to inf and
    // the uniform fallback would lose the 2:1 ratio (wave87).
    let tmax = teleport.iter().fold(0.0f64, |m, x| m.max(*x));
    if tmax > 0.0 && tmax.is_finite() {
        for x in teleport.iter_mut() {
            *x /= tmax;
        }
    }
    let tsum: f64 = teleport.iter().sum();
    if n > 0 && (!tsum.is_finite() || tsum <= 0.0) {
        teleport = vec![1.0 / n as f64; n];
    } else if (tsum - 1.0).abs() > 1e-9 {
        for x in teleport.iter_mut() {
            *x /= tsum;
        }
    }
    let teleport = &teleport[..];
    let mut rank = teleport.to_vec();
    let mut next = vec![0.0f64; n];
    let mut iters = 0usize;
    let mut delta = f64::INFINITY;
    let out_recip: Vec<f64> = adj
        .iter()
        .map(|a| {
            if a.is_empty() {
                0.0
            } else {
                1.0 / a.len() as f64
            }
        })
        .collect();
    let dangling: Vec<usize> = (0..n).filter(|&v| adj[v].is_empty()).collect();
    for it in 0..MAX_ITERS {
        iters = it + 1;
        let dangling_mass: f64 = dangling.iter().map(|&v| rank[v]).sum();
        let base = (1.0 - damping) + damping * dangling_mass;
        for v in 0..n {
            next[v] = base * teleport[v];
        }
        for s in 0..n {
            let contrib = damping * rank[s] * out_recip[s];
            if contrib == 0.0 {
                continue;
            }
            for &t in &adj[s] {
                next[t] += contrib;
            }
        }
        delta = rank
            .iter()
            .zip(next.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        std::mem::swap(&mut rank, &mut next);
        if delta < TOL {
            break;
        }
    }
    PageRankResult {
        scores: rank,
        iters,
        l1_delta: delta,
    }
}
pub fn pagerank(n: usize, edges: &[(usize, usize)]) -> PageRankResult {
    pagerank_teleport(n, edges, &vec![1.0 / n as f64; n], DAMPING)
}
pub fn ppr(n: usize, edges: &[(usize, usize)], seeds: &[usize]) -> PageRankResult {
    // seeds are a set: duplicates must not shrink the teleport mass below 1;
    // out-of-range seeds dropped (handle_op rejects), none valid -> uniform
    let mut uniq: Vec<usize> = seeds.iter().copied().filter(|&s| s < n).collect();
    uniq.sort_unstable();
    uniq.dedup();
    if uniq.is_empty() {
        return pagerank(n, edges);
    }
    let mut teleport = vec![0.0f64; n];
    let w = 1.0 / uniq.len() as f64;
    for &s in &uniq {
        teleport[s] = w;
    }
    pagerank_teleport(n, edges, &teleport, DAMPING)
}
pub fn top_k(scores: &[f64], k: usize) -> Vec<(usize, f64)> {
    // direct-API guard: non-finite scores sanitize to 0.0 (never JSON null,
    // never rank above finite scores); -0.0 canonicalizes to 0.0
    let clean = |s: f64| if s.is_finite() { s + 0.0 } else { 0.0 };
    let mut idx: Vec<usize> = (0..scores.len()).collect();
    idx.sort_by(|&a, &b| {
        clean(scores[b])
            .partial_cmp(&clean(scores[a]))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    idx.truncate(k);
    idx.into_iter().map(|i| (i, clean(scores[i]))).collect()
}
fn parse_graph(input: &Value) -> Result<(usize, Vec<(usize, usize)>), OrganelleError> {
    let n_v = field(input, "n")?;
    let n_u64 = n_v
        .as_u64()
        .ok_or_else(|| err(format!("n must be an integer, got {}", shape(n_v))))?;
    // Wave120: bound in u64 before casting (32-bit truncation).
    if n_u64 == 0 || n_u64 > 1_000_000 {
        return Err(err("n out of range 1..=1000000"));
    }
    let n = n_u64 as usize;
    let edges_v = field(input, "edges")?;
    let raw_edges = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
    if raw_edges.len() > 100_000 {
        return Err(err("too many edges (max 100000)"));
    }
    let mut edges = Vec::new();
    let mut seen: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for (i, e) in raw_edges.iter().enumerate() {
        let a = e
            .as_array()
            .ok_or_else(|| err(format!("edges[{i}] must be an array, got {}", shape(e))))?;
        if a.len() != 2 {
            return Err(err(format!(
                "edges[{i}] must have length 2, got length {}",
                a.len()
            )));
        }
        let mut st = [0u64; 2];
        for (j, v) in a.iter().enumerate() {
            st[j] = v.as_u64().ok_or_else(|| {
                err(format!(
                    "edges[{i}][{j}] must be an integer, got {}",
                    shape(v)
                ))
            })?;
        }
        let (s, t) = (st[0], st[1]);
        if s >= n as u64 || t >= n as u64 {
            return Err(err("edge endpoint out of range"));
        }
        let e = (s as usize, t as usize);
        if !seen.insert(e) {
            return Err(err("duplicate directed edge rejected"));
        }
        edges.push(e)
    }
    Ok((n, edges))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    if !matches!(op, "pagerank" | "ppr") {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    check_fields(
        input,
        match op {
            "ppr" => &["n", "edges", "seeds"],
            _ => &["n", "edges"],
        },
    )?;
    // Seeds shape/type/cap validated before edge rows (wave87: mistyped
    // seeds were masked by a malformed graph); range needs n, checked after.
    let seeds: Vec<usize> = if op == "ppr" {
        let seeds_v = field(input, "seeds")?;
        let raw_seeds = seeds_v
            .as_array()
            .ok_or_else(|| err(format!("seeds must be an array, got {}", shape(seeds_v))))?;
        if raw_seeds.len() > 100_000 {
            return Err(err("too many seeds (max 100000)"));
        }
        let seeds: Vec<usize> = raw_seeds
            .iter()
            .enumerate()
            .map(|(i, v)| {
                // Bound in u64 before casting: a seed >= 1_000_000 can
                // never be in range (n <= 1_000_000).
                match v.as_u64() {
                    Some(x) if x < 1_000_000 => Ok(x as usize),
                    Some(_) => Err(err("seeds empty/out of range")),
                    None => Err(err(format!(
                        "seeds[{i}] must be an integer, got {}",
                        shape(v)
                    ))),
                }
            })
            .collect::<Result<_, _>>()?;
        if seeds.is_empty() {
            return Err(err("seeds empty/out of range"));
        }
        seeds
    } else {
        Vec::new()
    };
    let (n, edges) = parse_graph(input)?;
    let r = match op {
        "pagerank" => pagerank(n, &edges),
        "ppr" => {
            if seeds.iter().any(|&s| s >= n) {
                return Err(err("seeds empty/out of range"));
            }
            ppr(n, &edges, &seeds)
        }
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    Ok(
        serde_json::json!({"scores": r.scores, "iters": r.iters, "l1_delta": r.l1_delta,
        "top_k": top_k(&r.scores, 10).iter().map(|(i, s)| serde_json::json!({"node": i, "score": s})).collect::<Vec<_>>()}),
    )
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pagerank".to_string(),
        codon: "pr".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference PageRank + Personalized PageRank organelle (inventory A01/A02); teleport length mismatch falls back to uniform; error echoes no invisible/control; missing/null/mistyped fields distinct"
            .to_string(),
        contracts: vec![
            Contract {
                op: "pagerank".to_string(),
                description: "power-iteration PageRank, damping 0.85 default".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n", "edges"],"properties":{"n":{"type":"integer","minimum":1,"maximum":1000000},"edges":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":999999}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "ppr".to_string(),
                description: "personalized PageRank from seed set".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n", "edges", "seeds"],"properties":{"n":{"type":"integer","minimum":1,"maximum":1000000},"edges":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":999999}}},"seeds":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","minimum":0,"maximum":999999}}}}),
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
    use super::*;
    #[test]
    fn known_graph() {
        // Original w1 fixture: 0->1->2->0, 3->0.
        let e = vec![(0, 1), (1, 2), (2, 0), (3, 0)];
        let r = pagerank(4, &e);
        assert!((r.scores.iter().sum::<f64>() - 1.0).abs() < 1e-6);
        assert!(r.scores[0] > r.scores[1] && r.scores[3] < r.scores[1]);
        let p = ppr(4, &e, &[3]);
        assert!(p.scores[3] > r.scores[3]);
        assert_eq!(top_k(&p.scores, 1)[0].0, 0);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
