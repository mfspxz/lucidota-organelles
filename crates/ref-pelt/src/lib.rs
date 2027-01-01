//! ref-pelt (codon `pe`) — A29 PELT + brute-force oracle, verbatim w3 temporal pelt.rs:1-178 + series.rs median/robust_sigma. ReadOnly, Proven.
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
        self.und_simple[v].len()
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.type_names
            .get(self.nodes[v].type_id as usize)
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
}
#[allow(dead_code)] // verbatim port shim; pelt ops take series input
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for e in input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?
    {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| err("edge must be [a,b] or [a,b,pred]"))?;
        let (x, y) = (a[0].as_u64(), a[1].as_u64());
        let p = if a.len() == 3 {
            a[2].as_u64().unwrap_or(0) as u8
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
    let types: Vec<u8> = input["node_types"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_u64().unwrap_or(0) as u8).collect())
        .unwrap_or_default();
    let ids: Vec<String> = input["node_ids"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    let nodes = (0..n)
        .map(|i| NodeMeta {
            id: ids.get(i).cloned().unwrap_or_else(|| i.to_string()),
            graph: 0,
            type_id: types.get(i).copied().unwrap_or(0),
            status: String::new(),
        })
        .collect();
    let type_names: Vec<String> = input["type_names"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("?").to_string())
                .collect()
        })
        .unwrap_or_else(|| vec!["?".to_string()]);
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

/// Wave146: extended invisible set (variation selectors incl.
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
/// Wave146: name the actual JSON shape; missing vs null vs mistyped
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

fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn series_from_input(input: &Value) -> Result<Vec<f64>, OrganelleError> {
    let sv = field(input, "series")?;
    let a = sv
        .as_array()
        .ok_or_else(|| err(format!("series must be an array, got {}", shape(sv))))?;
    if a.len() > 1_000_000 {
        return Err(err("series too long"));
    }
    a.iter()
        .enumerate()
        .map(|(i, v)| {
            // Integer magnitude compared before f64 conversion.
            let exact = if let Some(u) = v.as_u64() {
                (u <= 9_007_199_254_740_992).then_some(u as f64)
            } else if let Some(i) = v.as_i64() {
                (i.unsigned_abs() <= 9_007_199_254_740_992).then_some(i as f64)
            } else {
                v.as_f64()
            };
            exact.filter(|x| x.is_finite()).ok_or_else(|| {
                err(format!(
                    "series[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(v)
                ))
            })
        })
        .collect()
}
/// Median of a slice (copies + sorts; n is small here).
pub fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    // Wave146: NaN/inf silently sorted as Equal and returned a
    // plausible median.
    if v.iter().any(|x| !x.is_finite()) {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        let (a, b) = (v[n / 2 - 1], v[n / 2]);
        // Halved fallback: (1e308+1e308)/2 overflowed although the
        // median is finite. Direct form unchanged when finite.
        if (a + b).is_finite() {
            (a + b) / 2.0
        } else {
            a / 2.0 + b / 2.0
        }
    }
}

/// Robust sigma from first differences (MAD-based, the standard CPD scale
/// estimator): sigma = 1.4826 * median(|diff - median(diff)|) / sqrt(2).
/// Fallback chain (each step only when the previous is degenerate):
/// diff MAD -> diff mean absolute deviation (x sqrt(pi/2), the MAD
/// consistency factor's mean-deviation analogue) -> series MAD -> 1.0.
/// The mean-deviation step matters for count data: daily counts are
/// integers, so >50% of diffs can be identical and the diff MAD is 0 even
/// though the series is noisy.
pub fn robust_sigma(y: &[f64]) -> f64 {
    if y.len() < 2 {
        return 1.0;
    }
    if y.iter().any(|x| !x.is_finite()) {
        return f64::NAN;
    }
    // Scale huge series first: diffs/deviations overflowed although
    // sigma itself is finite. Result rescaled; genuine overflow
    // stays inf for callers to reject.
    let scale = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if scale > 1e150 && scale.is_finite() {
        let scaled: Vec<f64> = y.iter().map(|v| v / scale).collect();
        return robust_sigma(&scaled) * scale;
    }
    let diffs: Vec<f64> = y.windows(2).map(|w| w[1] - w[0]).collect();
    let med = median(diffs.clone());
    let mad = median(diffs.iter().map(|d| (d - med).abs()).collect());
    // Degenerate threshold relative at tiny scales: an absolute
    // 1e-12 made sigma 1.0 for a varying 1e-200-scale series.
    let eps = 1e-12 * scale.min(1.0);
    let s = 1.4826 * mad / std::f64::consts::SQRT_2;
    if s > eps {
        return s;
    }
    let mean_abs: f64 = diffs.iter().map(|d| (d - med).abs()).sum::<f64>() / diffs.len() as f64;
    let s_mean = (std::f64::consts::PI / 2.0).sqrt() * mean_abs / std::f64::consts::SQRT_2;
    if s_mean > eps {
        return s_mean;
    }
    let med_y = median(y.to_vec());
    let mad_y = median(y.iter().map(|v| (v - med_y).abs()).collect());
    let s2 = 1.4826 * mad_y;
    if s2 > eps {
        s2
    } else {
        1.0
    }
}
// PELT — Pruned Exact Linear Time change-point detection
// (Killick, Fearnhead & Eckley 2012), L2 (Gaussian mean-shift) cost.
//
// Exact-optimal offline segmentation: the pruning step removes only
// candidates provably dominated for all future times, so the result equals
// the unpruned dynamic programme (verified in tests against
// [`pelt_bruteforce`]). O(n) expected time for series with a linear number
// of changepoints.
//
// Cost of segment y[s..t] (t exclusive) via prefix sums:
//   C(s,t) = (S2[t]-S2[s]) - (S1[t]-S1[s])^2 / (t-s)
// DP: F(0) = -beta; F(t) = min_s F(s) + C(s,t) + beta.
// Pruning (K=0 for L2): drop s when F(s) + C(s,p) >= F(p), where the pruner
// p = t - min_seg is the most recent position already eligible as a segment
// start for every future T. (Pruning against t itself is unsound with
// min_seg > 1: t is not yet eligible for T in (t, t + min_seg).)
//
// Penalty: BIC-style beta = 2 * sigma^2 * ln(n) with sigma from the
// MAD of first differences ([`crate::series::robust_sigma`]); callers may
// pass an explicit beta instead. The penalty is the real hyperparameter
// (R2 §1.4); it is recorded in every artifact, never hidden.

/// PELT configuration.
#[derive(Debug, Clone, Copy)]
pub struct PeltConfig {
    /// Penalty per changepoint. Use [`bic_penalty`] for the default.
    pub penalty: f64,
    /// Minimum segment length in samples (days for daily series).
    pub min_seg: usize,
}

/// BIC-style penalty: beta = 2 * sigma^2 * ln(n).
pub fn bic_penalty(y: &[f64]) -> f64 {
    if y.len() < 2 {
        return f64::INFINITY;
    }
    let sigma = robust_sigma(y);
    2.0 * sigma * sigma * (y.len() as f64).ln()
}

/// Wave146: triple-double prefix sums. Plain f64 prefixes cancelled
/// genuine segment cost when an outlier first point defeated centring
/// (segment [1e16, 1e16+2] cost spurious ~3.6e16 instead of 2);
/// double-double resolution at 1e32 was still only ~4.
type Td = [f64; 3];
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}
fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    (p, a.mul_add(b, -p))
}
fn td_renorm(comps: &[f64]) -> Td {
    // Grow-expansion insertion, then keep the 3 largest components.
    let mut sorted: Vec<f64> = comps.iter().copied().filter(|c| *c != 0.0).collect();
    sorted.sort_by(|a, b| b.abs().partial_cmp(&a.abs()).unwrap());
    let mut out: Vec<f64> = Vec::new();
    for c in sorted {
        let mut q = c;
        let mut next: Vec<f64> = Vec::new();
        for o in out {
            let (sum, e) = two_sum(q, o);
            next.push(e);
            q = sum;
        }
        next.push(q);
        out = next.into_iter().filter(|x| *x != 0.0).collect();
    }
    out.sort_by(|a, b| b.abs().partial_cmp(&a.abs()).unwrap());
    let mut td = [0.0; 3];
    for (i, v) in out.into_iter().take(3).enumerate() {
        td[i] = v;
    }
    td
}
fn td_add(a: Td, b: Td) -> Td {
    td_renorm(&[a[0], a[1], a[2], b[0], b[1], b[2]])
}
fn td_add_f64(a: Td, b: f64) -> Td {
    td_renorm(&[a[0], a[1], a[2], b])
}
fn td_sub(a: Td, b: Td) -> Td {
    td_renorm(&[a[0], a[1], a[2], -b[0], -b[1], -b[2]])
}
fn td_square(a: Td) -> Td {
    let mut comps = Vec::with_capacity(18);
    for x in a {
        for y in a {
            let (p, e) = two_prod(x, y);
            comps.push(p);
            comps.push(e);
        }
    }
    td_renorm(&comps)
}
fn td_div_f64(a: Td, d: f64) -> Td {
    let q = a[0] / d;
    let (p, e) = two_prod(q, d);
    let r = td_renorm(&[a[0], a[1], a[2], -p, -e]);
    let q2 = r[0] / d;
    let (p2, e2) = two_prod(q2, d);
    let r2 = td_renorm(&[r[0], r[1], r[2], -p2, -e2]);
    td_renorm(&[q, q2, r2[0] / d])
}
fn prefix_sums(y: &[f64]) -> (Vec<Td>, Vec<Td>) {
    let mut s1 = vec![[0.0; 3]; y.len() + 1];
    let mut s2 = vec![[0.0; 3]; y.len() + 1];
    for i in 0..y.len() {
        s1[i + 1] = td_add_f64(s1[i], y[i]);
        let (p, e) = two_prod(y[i], y[i]);
        s2[i + 1] = td_add(s2[i], [p, e, 0.0]);
    }
    (s1, s2)
}
/// Segment cost C(s,t) for y[s..t] from prefix sums. Clamped at 0
/// (float error can make a constant segment's cost tiny-negative).
fn cost(s1: &[Td], s2: &[Td], s: usize, t: usize) -> f64 {
    debug_assert!(s < t);
    let n = (t - s) as f64;
    let sum = td_sub(s1[t], s1[s]);
    let sq = td_sub(s2[t], s2[s]);
    let c = td_sub(sq, td_div_f64(td_square(sum), n));
    (c[0] + c[1] + c[2]).max(0.0)
}

fn scaled_series(y: &[f64], penalty: f64) -> (Vec<f64>, f64, f64) {
    // Prefix squares overflow for |y| > ~1e154 although costs can be
    // finite (constant series cost 0). Segment on y/scale with
    // penalty/scale^2; changepoints are scale-invariant.
    let scale = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if scale > 1e150 && scale.is_finite() {
        let scaled_penalty = penalty / scale / scale;
        (
            y.iter().map(|v| v / scale).collect(),
            // A positive penalty must not underflow to exactly 0:
            // that flips tie-breaking to maximal changepoints on a
            // constant huge series. Smallest subnormal preserves
            // "positive but negligible".
            if penalty > 0.0 && scaled_penalty == 0.0 {
                f64::from_bits(1)
            } else {
                scaled_penalty
            },
            scale,
        )
    } else {
        // Centre by the first point (segment cost is shift-invariant):
        // prefix squares at a 1e12 offset cancelled genuine costs to 0.
        let c = y.first().copied().unwrap_or(0.0);
        let centred: Vec<f64> = y.iter().map(|v| v - c).collect();
        if centred.iter().all(|v| v.is_finite()) {
            (centred, penalty, 1.0)
        } else {
            (y.to_vec(), penalty, 1.0)
        }
    }
}

/// PELT segmentation. Returns changepoint positions t in 1..n: a changepoint
/// at t means a new segment starts at index t (the segment y[..t] ends).
pub fn pelt(y: &[f64], cfg: &PeltConfig) -> Vec<usize> {
    pelt_inner(y, cfg, None).unwrap_or_default()
}
fn pelt_inner(y: &[f64], cfg: &PeltConfig, eval_cap: Option<u64>) -> Option<Vec<usize>> {
    if !cfg.penalty.is_finite() || cfg.penalty < 0.0 {
        return Some(vec![]);
    }
    let (y_owned, penalty, _scale) = scaled_series(y, cfg.penalty);
    let y = &y_owned[..];
    let cfg = &PeltConfig {
        penalty,
        min_seg: cfg.min_seg,
    };
    let n = y.len();
    if n < 2 || cfg.min_seg == 0 || n < 2 * cfg.min_seg {
        return Some(vec![]);
    }
    let beta = cfg.penalty;
    let (s1, s2) = prefix_sums(y);
    let mut evals: u64 = 0;
    // F[t] = optimal penalised cost of segmenting y[..t]; prev[t] = last cp.
    let mut f = vec![f64::INFINITY; n + 1];
    let mut prev = vec![0usize; n + 1];
    f[0] = -beta;
    // Candidate last-changepoint positions, kept sorted ascending.
    let mut r: Vec<usize> = vec![0];
    for t in cfg.min_seg..=n {
        let mut best = f64::INFINITY;
        let mut best_s = 0usize;
        for &s in &r {
            if t - s < cfg.min_seg {
                continue;
            }
            evals += 1;
            if eval_cap.is_some_and(|cap| evals > cap) {
                return None;
            }
            let v = f[s] + cost(&s1, &s2, s, t) + beta;
            if v < best {
                best = v;
                best_s = s;
            }
        }
        f[t] = best;
        prev[t] = best_s;
        // Prune (sound with min_seg): s is dominated by pruner p when
        // F(s) + C(s,p) >= F(p), but only once p itself is eligible as a
        // segment start for every future T — i.e. p <= t - min_seg. The
        // most recent such pruner is p = t - min_seg. Pruning against t
        // itself would be unsound: t is not yet eligible for T in
        // (t, t + min_seg), where s might still be uniquely optimal.
        let p = t - cfg.min_seg;
        if f[p].is_finite() {
            r.retain(|&s| s >= p || f[s] + cost(&s1, &s2, s, p) < f[p]);
        }
        if t < n {
            r.push(t);
        }
    }
    // Backtrack from n.
    let mut cps = Vec::new();
    let mut t = n;
    while t > 0 {
        let s = prev[t];
        if s == 0 {
            break;
        }
        cps.push(s);
        t = s;
    }
    cps.reverse();
    Some(cps)
}

/// Unpruned O(n^2) dynamic programme — the exactness oracle for [`pelt`].
/// Same cost, same penalty, same min_seg; only the pruning differs.
pub fn pelt_bruteforce(y: &[f64], cfg: &PeltConfig) -> Vec<usize> {
    if !cfg.penalty.is_finite() || cfg.penalty < 0.0 {
        return vec![];
    }
    let (y_owned, penalty, _scale) = scaled_series(y, cfg.penalty);
    let y = &y_owned[..];
    let cfg = &PeltConfig {
        penalty,
        min_seg: cfg.min_seg,
    };
    let n = y.len();
    if n < 2 || cfg.min_seg == 0 || n < 2 * cfg.min_seg {
        return vec![];
    }
    let beta = cfg.penalty;
    let (s1, s2) = prefix_sums(y);
    let mut f = vec![f64::INFINITY; n + 1];
    let mut prev = vec![0usize; n + 1];
    f[0] = -beta;
    for t in cfg.min_seg..=n {
        let mut best = f64::INFINITY;
        let mut best_s = 0usize;
        for (s, &f_s) in f.iter().enumerate().take(t - cfg.min_seg + 1) {
            let v = f_s + cost(&s1, &s2, s, t) + beta;
            if v < best {
                best = v;
                best_s = s;
            }
        }
        f[t] = best;
        prev[t] = best_s;
    }
    let mut cps = Vec::new();
    let mut t = n;
    while t > 0 {
        let s = prev[t];
        if s == 0 {
            break;
        }
        cps.push(s);
        t = s;
    }
    cps.reverse();
    cps
}

/// Total penalised cost of a segmentation (for cross-checks).
pub fn total_cost(y: &[f64], cps: &[usize], penalty: f64) -> f64 {
    // Normalize changepoints: unsorted/duplicate/out-of-range entries
    // underflowed usize in cost() and panicked (direct API).
    let mut cps: Vec<usize> = cps
        .iter()
        .copied()
        .filter(|&cp| cp > 0 && cp < y.len())
        .collect();
    cps.sort_unstable();
    cps.dedup();
    let cps = &cps[..];
    let (y_owned, penalty, scale) = scaled_series(y, penalty);
    let y = &y_owned[..];
    let n = y.len();
    let (s1, s2) = prefix_sums(y);
    let mut total = 0.0;
    let mut prev = 0;
    for &cp in cps.iter().chain(std::iter::once(&n)) {
        total += cost(&s1, &s2, prev, cp);
        prev = cp;
    }
    // Rescale: genuine overflow stays inf for callers to reject.
    (total + penalty * cps.len() as f64) * scale * scale
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    if op != "pelt" && op != "bruteforce" {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    check_fields(input, &["series", "penalty", "min_seg"])?;
    // Optionals first: mistyped penalty/min_seg were masked by a
    // malformed series.
    let penalty_opt = match input.get("penalty") {
        None => None,
        Some(v) => {
            // Integer magnitude compared before f64 conversion:
            // >2^53 penalties were silently rounded (series already was).
            let exact = if let Some(u) = v.as_u64() {
                (u <= 9_007_199_254_740_992).then_some(u as f64)
            } else if let Some(i) = v.as_i64() {
                (i.unsigned_abs() <= 9_007_199_254_740_992).then_some(i as f64)
            } else {
                v.as_f64()
            };
            let p = exact
                .filter(|p| p.is_finite() && *p >= 0.0)
                .ok_or_else(|| {
                    err(format!(
                        "penalty must be a finite number >= 0 (integers within 2^53), got {}",
                        shape(v)
                    ))
                })?;
            Some(nz(p))
        }
    };
    let min_seg = match input.get("min_seg") {
        None => 2usize,
        Some(v) => {
            let m = v
                .as_u64()
                .ok_or_else(|| err(format!("min_seg must be an integer, got {}", shape(v))))?;
            if m == 0 || m > 100_000 {
                return Err(err("min_seg must be in [1, 100000]"));
            }
            m as usize
        }
    };
    let y = series_from_input(input)?;
    let penalty = match penalty_opt {
        Some(p) => p,
        None => {
            if y.len() < 2 {
                return Err(err("series needs >= 2 points for BIC penalty"));
            }
            let p = bic_penalty(&y);
            if !p.is_finite() {
                return Err(err("BIC penalty not finite"));
            }
            nz(p)
        }
    };
    if op == "bruteforce" && (y.len() as u128) * (y.len() as u128) > 10_000_000 {
        return Err(err("bruteforce work exceeds 10000000 (n^2 cap)"));
    }
    let cfg = PeltConfig { penalty, min_seg };
    let cps = if op == "pelt" {
        // Candidate evaluations are quadratic worst-case; budget them
        // like bruteforce's n^2 cap.
        pelt_inner(&y, &cfg, Some(10_000_000))
            .ok_or_else(|| err("pelt work exceeds 10000000 candidate evaluations"))?
    } else {
        pelt_bruteforce(&y, &cfg)
    };
    let tc = total_cost(&y, &cps, penalty);
    if !tc.is_finite() {
        return Err(err("total_cost not finite"));
    }
    Ok(serde_json::json!({"changepoints": cps, "penalty": penalty,
        "min_seg": cfg.min_seg, "total_cost": nz(tc), "n": y.len()}))
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pelt".to_string(),
        codon: "pe".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference PELT change-point organelle (inventory A29)".to_string(),
        contracts: vec![
            Contract {
                op: "pelt".to_string(),
                description:
                    "PELT exact segmentation, L2 cost; penalty/min_seg optional (BIC penalty default); penalty >= 0; finite series; integers within 2^53; 10000000 work cap"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["series"],"properties":{"series":{"type":"array","description":"finite series; integers within 2^53; 10000000 work cap","maxItems":1000000,"items":{"type":"number"}},"penalty":{"type":"number","description":"penalty >= 0; BIC penalty default when omitted; integers within 2^53","minimum":0},"min_seg":{"type":"integer","minimum":1,"maximum":100000,"default":2}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bruteforce".to_string(),
                description: "Unpruned DP oracle, same cost/penalty; penalty >= 0; finite series; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["series"],"properties":{"series":{"type":"array","description":"finite series; integers within 2^53; 10000000 work cap","maxItems":1000000,"items":{"type":"number"}},"penalty":{"type":"number","description":"penalty >= 0; BIC penalty default when omitted; integers within 2^53","minimum":0},"min_seg":{"type":"integer","minimum":1,"maximum":100000,"default":2}}}),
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
