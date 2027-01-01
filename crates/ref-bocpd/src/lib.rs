//! ref-bocpd (codon `bo`) — A31 Bayesian online CPD, verbatim w3 temporal bocpd.rs:1-269 + series helpers. ReadOnly, Proven.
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
/// Wave148: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — these leaked through error echoes; truncation is
/// marked with U+2026.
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
/// Wave148: name the actual JSON shape; missing vs null vs mistyped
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
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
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
        self.und_simple.get(v).map_or(0, |a| a.len())
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.nodes
            .get(v)
            .and_then(|n| self.type_names.get(n.type_id as usize))
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
}
#[allow(dead_code)]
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
fn series_from_input(input: &Value) -> Result<Vec<f64>, OrganelleError> {
    let v = input
        .get("series")
        .ok_or_else(|| err("series: missing required field"))?;
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("series must be an array, got {}", shape(v))))?;
    if a.len() > 1_000_000 {
        return Err(err("series exceeds 1000000 entries"));
    }
    a.iter()
        .enumerate()
        .map(|(i, v)| {
            // Integer magnitude compared before conversion (>2^53 rounds).
            let exact = match (v.as_i64(), v.as_u64()) {
                (Some(i), _) => i.unsigned_abs() <= (1u64 << 53),
                (None, Some(u)) => u <= (1u64 << 53),
                _ => true,
            };
            v.as_f64()
                .filter(|x| x.is_finite() && exact)
                .ok_or_else(|| {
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
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        nz(v[n / 2])
    } else {
        nz(v[n / 2 - 1] / 2.0 + v[n / 2] / 2.0)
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
    let max_abs = y.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let diff_overflow = y.windows(2).any(|w| !(w[1] - w[0]).is_finite());
    // Constant series keeps the pinned 1.0 fallback at any scale.
    if y.iter().all(|x| *x == y[0]) {
        return 1.0;
    }
    if max_abs > 0.0 && (diff_overflow || max_abs < 1e-6) {
        // (was <1e-100: the inner absolute 1e-12 floor destroyed sigma
        // for genuinely varying series at e.g. 1e-50 scale)
        // Scale-relative sigma: absolute 1e-12 floor / diff overflow
        // otherwise destroys the estimate at extreme magnitudes.
        let scaled: Vec<f64> = y.iter().map(|x| x / max_abs).collect();
        if let Some(s) = robust_sigma_inner(&scaled) {
            return s * max_abs;
        }
    } else if let Some(s) = robust_sigma_inner(y) {
        return s;
    }
    // Wave148: non-constant series whose variation is tiny relative to
    // its offset (e.g. a 1e-13 step at 1.0) fell through every absolute
    // 1e-12 floor to sigma=1.0, breaking translation invariance.
    // Rescale by the variation itself (max |diff|) and retry; the
    // dimensionless estimate is then scaled back.
    let scale = y
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f64, f64::max);
    if scale > 0.0 && scale.is_finite() {
        let scaled: Vec<f64> = y.iter().map(|x| x / scale).collect();
        if let Some(s) = robust_sigma_inner(&scaled) {
            return s * scale;
        }
    }
    1.0
}
/// `None` is the degenerate-floor fallback (caller decides rescaling);
/// a legitimate estimate of exactly 1.0 stays `Some(1.0)`.
fn robust_sigma_inner(y: &[f64]) -> Option<f64> {
    if y.len() < 2 {
        return None;
    }
    let diffs: Vec<f64> = y.windows(2).map(|w| w[1] - w[0]).collect();
    let med = median(diffs.clone());
    let mad = median(diffs.iter().map(|d| (d - med).abs()).collect());
    let s = 1.4826 * mad / std::f64::consts::SQRT_2;
    if s.is_finite() && s > 1e-12 {
        return Some(s);
    }
    let mean_abs: f64 = diffs.iter().map(|d| (d - med).abs()).sum::<f64>() / diffs.len() as f64;
    let s_mean = (std::f64::consts::PI / 2.0).sqrt() * mean_abs / std::f64::consts::SQRT_2;
    if s_mean.is_finite() && s_mean > 1e-12 {
        return Some(s_mean);
    }
    let med_y = median(y.to_vec());
    let mad_y = median(y.iter().map(|v| (v - med_y).abs()).collect());
    let s2 = 1.4826 * mad_y;
    if s2.is_finite() && s2 > 1e-12 {
        Some(s2)
    } else {
        None
    }
}
// Bayesian Online Change-Point Detection (Adams & MacKay 2007).
//
// Maintains a posterior over run length r_t (time since the last
// changepoint) with a Gaussian unknown-mean/unknown-variance likelihood
// under a Normal-Inverse-Gamma prior, and a constant hazard H(r) = 1/lambda.
// The predictive distribution for each run-length hypothesis is Student-t.
//
// A changepoint candidate is emitted at t when the posterior mass on
// r_t = 0 (a change *at* t) exceeds `cp_threshold` (default 0.5) and the
// gap since the last emitted candidate is >= `min_gap` days. Candidates
// are votes for the ensemble, never standalone output (§4C).
//
// Numerics: all run-length weights are kept in log space with log-sum-exp
// normalisation each step. Run lengths are truncated at `max_run`
// (default 500): the capped hypothesis absorbs all longer runs (growth
// from r = max_run stays at max_run, mass added via logaddexp, stats
// updated as the longest run) — a documented approximation. Dropping the
// capped mass instead would force a spurious reset every max_run steps.
//
// Prior: mu0 = median(y), kappa0 = 1, alpha0 = 1, beta0 = sigma^2 with
// sigma = robust MAD sigma. The prior is weak (one pseudo-observation);
// BOCPD's known prior sensitivity (R2 §1.4) is why it is one vote of three.

/// BOCPD configuration.
#[derive(Debug, Clone, Copy)]
pub struct BocpdConfig {
    /// Expected run length (days) for the constant hazard 1/lambda.
    pub lambda: f64,
    /// Posterior P(r_t = 0) threshold for emitting a candidate.
    pub cp_threshold: f64,
    /// Minimum gap (samples) between emitted candidates.
    pub min_gap: usize,
    /// Run-length truncation cap.
    pub max_run: usize,
}

impl Default for BocpdConfig {
    fn default() -> Self {
        BocpdConfig {
            lambda: 50.0,
            cp_threshold: 0.5,
            min_gap: 7,
            max_run: 500,
        }
    }
}

/// One BOCPD changepoint candidate.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct BocpdCandidate {
    /// Index in the series where the change is detected.
    pub index: usize,
    /// Posterior P(r_t = 0) at the candidate.
    pub cp_prob: f64,
    /// MAP run length at the candidate (usually 0 or small).
    pub map_run_length: usize,
}

/// Sufficient statistics for one run-length hypothesis under the NIG prior.
#[derive(Debug, Clone, Copy)]
struct Nig {
    /// Posterior mean.
    mu: f64,
    /// Posterior pseudo-count.
    kappa: f64,
    /// Posterior shape.
    alpha: f64,
    /// Posterior scale.
    beta: f64,
}

impl Nig {
    fn new(mu0: f64, sigma2: f64) -> Self {
        Nig {
            mu: mu0,
            kappa: 1.0,
            alpha: 1.0,
            beta: sigma2,
        }
    }

    /// Log predictive density of x under the Student-t predictive.
    fn log_pred(&self, x: f64) -> f64 {
        // Student-t: df = 2*alpha, loc = mu, scale^2 = beta*(kappa+1)/(alpha*kappa)
        let df = 2.0 * self.alpha;
        let var = self.beta * (self.kappa + 1.0) / (self.alpha * self.kappa);
        let z = (x - self.mu) / var.sqrt();
        // log Gamma((df+1)/2) - log Gamma(df/2) - 0.5*log(df*pi*var)
        //   - ((df+1)/2) * log(1 + z^2/df)
        let lgamma_half = |v: f64| ln_gamma(v);
        let tail = if (z * z).is_finite() {
            ((df + 1.0) / 2.0) * (1.0 + z * z / df).ln()
        } else {
            // z^2 overflowed; log(1+z^2/df) = 2 ln|z| - ln df asymptotically.
            ((df + 1.0) / 2.0) * (2.0 * z.abs().ln() - df.ln())
        };
        lgamma_half((df + 1.0) / 2.0)
            - lgamma_half(df / 2.0)
            - 0.5 * (df * std::f64::consts::PI * var).ln()
            - tail
    }

    /// Posterior update after observing x.
    fn update(&self, x: f64) -> Nig {
        let kappa_n = self.kappa + 1.0;
        let mu_n = (self.kappa * self.mu + x) / kappa_n;
        let alpha_n = self.alpha + 0.5;
        let beta_n = self.beta + self.kappa * (x - self.mu).powi(2) / (2.0 * kappa_n);
        Nig {
            mu: mu_n,
            kappa: kappa_n,
            alpha: alpha_n,
            beta: beta_n,
        }
    }
}

/// Lanczos approximation of ln Gamma (g=7, 9 coefficients). Accurate to
/// ~1e-15 for positive arguments — far tighter than BOCPD needs.
#[allow(clippy::excessive_precision)] // standard published coefficients
fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.99999999999980993,
        676.5203681218851,
        -1259.1392167224028,
        771.32342877765313,
        -176.61502916214059,
        12.507343278686905,
        -0.13857109526572012,
        9.9843695780195716e-6,
        1.5056327351493116e-7,
    ];
    if x < 0.5 {
        // Reflection: Gamma(1-x)*Gamma(x) = pi / sin(pi*x).
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    for (i, &c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// Run BOCPD over the series. Returns (candidates, cp_prob_series) where
/// cp_prob_series[t] = P(r_t = 0), the posterior changepoint probability.
pub fn bocpd(y: &[f64], cfg: &BocpdConfig) -> (Vec<BocpdCandidate>, Vec<f64>) {
    let n = y.len();
    if n < 2 {
        return (vec![], vec![]);
    }
    // Direct-API config sanitization: invalid values fall back to defaults
    // instead of producing NaN probabilities.
    let d = BocpdConfig::default();
    let cfg_owned = BocpdConfig {
        lambda: if cfg.lambda.is_finite() && cfg.lambda > 1.0 {
            cfg.lambda
        } else {
            d.lambda
        },
        cp_threshold: if cfg.cp_threshold.is_finite() {
            cfg.cp_threshold.clamp(0.0, 1.0)
        } else {
            d.cp_threshold
        },
        min_gap: cfg.min_gap,
        max_run: cfg.max_run.max(1),
    };
    let cfg = &cfg_owned;
    // Probabilities are scale-invariant; rescale extreme magnitudes so
    // sigma^2 / diffs neither overflow nor underflow to the absolute floor.
    let max_abs = y.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let scaled;
    let y: &[f64] = if max_abs > 0.0 && !(1e-100..=1e100).contains(&max_abs) {
        scaled = y.iter().map(|x| x / max_abs).collect::<Vec<_>>();
        &scaled
    } else {
        y
    };
    let mu0 = median(y.to_vec());
    let sigma = robust_sigma(y);
    let sigma2 = sigma * sigma;
    // 1/lambda underflows to 0 at lambda=1e308 (log hazard -inf);
    // log1p keeps survival accurate for lambda near 1.
    let log_hazard = -cfg.lambda.ln();
    let log_survival = (-1.0 / cfg.lambda).ln_1p();

    // log R[r] = log posterior of run length r at the current step.
    // Start: r=0 with probability 1 before any observation.
    let mut log_r = vec![f64::NEG_INFINITY; 1];
    log_r[0] = 0.0;
    // NIG stats per run-length hypothesis (aligned with log_r).
    let mut stats = vec![Nig::new(mu0, sigma2)];

    let mut cp_probs = Vec::with_capacity(n);
    let mut candidates = Vec::new();
    let mut last_candidate: Option<usize> = None;

    for (t, &x) in y.iter().enumerate() {
        let r_len = log_r.len();
        // Predictive log-density per hypothesis.
        let log_pred: Vec<f64> = stats.iter().map(|s| s.log_pred(x)).collect();
        // Changepoint branch: if a change occurred at t, x_t comes from a
        // NEW run, so it is predicted by the PRIOR predictive — not by the
        // old runs. (Using the run predictives here was a bug: it made
        // P(r_t = 0) collapse to the hazard rate, ~0.02, at every step,
        // and the detector never fired on real steps. Caught by the W3
        // real-data run + the step test after the normalisation fix.)
        // log_r is normalised, so sum_r R(r) = 1 and no sum is needed.
        let log_cp = Nig::new(mu0, sigma2).log_pred(x) + log_hazard;
        // Growth branch: r -> r+1 with survival. The capped hypothesis
        // (r = max_run) ABSORBS longer runs: growth from r = max_run stays
        // at max_run (mass added via logaddexp). Dropping that mass was a
        // second bug: it forced P(r_t = 0) -> 1 every max_run steps in
        // quiet stretches (candidates at exactly 500-step intervals).
        let mut log_r_new = vec![f64::NEG_INFINITY; (r_len + 1).min(cfg.max_run + 1)];
        log_r_new[0] = log_cp;
        for (r, &lr) in log_r.iter().enumerate() {
            if !lr.is_finite() {
                continue;
            }
            let new_r = (r + 1).min(cfg.max_run);
            let v = lr + log_pred[r] + log_survival;
            log_r_new[new_r] = log_add_exp(log_r_new[new_r], v);
        }
        // Normalise.
        let lse = log_sum_exp(&log_r_new);
        for v in log_r_new.iter_mut() {
            *v -= lse;
        }
        // log_r_new[0] is ALREADY normalised here: P(r_t = 0) = exp of it.
        // (Subtracting lse a second time was a bug: it inflated cp_prob
        // past 1 on large-magnitude series. Caught by the W3 real-data run.)
        let cp_prob = log_r_new[0].exp();
        cp_probs.push(cp_prob);

        // Update NIG stats: hypothesis r=0 resets to the prior; r+1 updates
        // from r. The capped slot keeps the stats of the longest run
        // (updated each step) — the documented truncation approximation.
        let mut stats_new = Vec::with_capacity(log_r_new.len());
        stats_new.push(Nig::new(mu0, sigma2));
        for (r, stat) in stats.iter().enumerate() {
            let new_r = (r + 1).min(cfg.max_run);
            if new_r >= stats_new.len() {
                stats_new.push(stat.update(x));
            } else if new_r == cfg.max_run {
                // Two hypotheses collapse into the cap (r = max_run - 1
                // growing in, r = max_run staying): keep the longer run's
                // stats, i.e. the update of the r = max_run hypothesis.
                if r == cfg.max_run {
                    stats_new[new_r] = stat.update(x);
                }
            }
        }
        log_r = log_r_new;
        stats = stats_new;

        // Candidate emission.
        let gap_ok = last_candidate.is_none_or(|l| t - l >= cfg.min_gap);
        // No candidate at t=0: no prior run to change from.
        if t > 0 && cp_prob > cfg.cp_threshold && gap_ok {
            let map_r = log_r
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
                .map(|(r, _)| r)
                .unwrap_or(0);
            candidates.push(BocpdCandidate {
                index: t,
                cp_prob,
                map_run_length: map_r,
            });
            last_candidate = Some(t);
        }
    }
    (candidates, cp_probs)
}

fn log_sum_exp(xs: &[f64]) -> f64 {
    let m = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if m == f64::NEG_INFINITY {
        return f64::NEG_INFINITY;
    }
    m + xs.iter().map(|x| (x - m).exp()).sum::<f64>().ln()
}

/// log(exp(a) + exp(b)), stable.
fn log_add_exp(a: f64, b: f64) -> f64 {
    if a == f64::NEG_INFINITY {
        return b;
    }
    if b == f64::NEG_INFINITY {
        return a;
    }
    let m = a.max(b);
    m + ((a - m).exp() + (b - m).exp()).ln()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bocpd" => {
            check_fields(
                input,
                &["series", "lambda", "cp_threshold", "min_gap", "max_run"],
            )?;
            // Config first: mistyped options must not be masked by series.
            let d = BocpdConfig::default();
            let lambda = match input.get("lambda") {
                None => d.lambda,
                Some(v) => {
                    // Integer magnitude compared before conversion.
                    let exact = match (v.as_i64(), v.as_u64()) {
                        (Some(i), _) => i.unsigned_abs() <= (1u64 << 53),
                        (None, Some(u)) => u <= (1u64 << 53),
                        _ => true,
                    };
                    v.as_f64()
                        .filter(|f| exact && f.is_finite() && *f > 1.0)
                        .ok_or_else(|| {
                            err(format!(
                                "lambda must be a finite number > 1, got {}",
                                shape(v)
                            ))
                        })?
                }
            };
            let cp_threshold = match input.get("cp_threshold") {
                None => d.cp_threshold,
                Some(v) => v
                    .as_f64()
                    .filter(|f| (0.0..=1.0).contains(f))
                    .ok_or_else(|| {
                        err(format!(
                            "cp_threshold must be a number in [0, 1], got {}",
                            shape(v)
                        ))
                    })?,
            };
            let min_gap = match input.get("min_gap") {
                None => d.min_gap,
                Some(v) => {
                    let n = v.as_u64().filter(|n| *n <= 1_000_000).ok_or_else(|| {
                        err(format!(
                            "min_gap must be an integer in [0,1000000], got {}",
                            shape(v)
                        ))
                    })?;
                    n as usize
                }
            };
            let max_run = match input.get("max_run") {
                None => d.max_run,
                Some(v) => {
                    let n = v
                        .as_u64()
                        .filter(|n| (1..=10_000).contains(n))
                        .ok_or_else(|| {
                            err(format!(
                                "max_run must be an integer in [1,10000], got {}",
                                shape(v)
                            ))
                        })?;
                    n as usize
                }
            };
            let y = series_from_input(input)?;
            if y.len() < 2 {
                return Err(err("series must have at least 2 points"));
            }
            if y.len().saturating_mul(max_run.min(y.len())) > 10_000_000 {
                return Err(err("series*max_run work exceeds 10000000"));
            }
            let cfg = BocpdConfig {
                lambda,
                cp_threshold,
                min_gap,
                max_run,
            };
            let (mut cands, cp_probs) = bocpd(&y, &cfg);
            if cp_probs.len() != y.len()
                || cp_probs
                    .iter()
                    .any(|p| !p.is_finite() || *p < -1e-9 || *p > 1.0 + 1e-9)
            {
                return Err(err("cp_probs not finite probabilities"));
            }
            let cp_probs: Vec<f64> = cp_probs.iter().map(|p| nz(p.clamp(0.0, 1.0))).collect();
            for c in &mut cands {
                c.cp_prob = nz(c.cp_prob.clamp(0.0, 1.0));
            }
            Ok(
                serde_json::json!({"candidates": serde_json::to_value(&cands).unwrap(),
                "cp_probs": cp_probs, "n": y.len()}),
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
        name: "bocpd".to_string(),
        codon: "bo".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference BOCPD change-point organelle (inventory A31)".to_string(),
        contracts: vec![Contract {
            op: "bocpd".to_string(),
            description: "Bayesian online changepoint candidates + P(r=0) series; series length in [2, 1000000]; lambda > 1 exclusive; cp_threshold in [0, 1]; min_gap default 7; max_run default 500; integers within 2^53; 10000000 work cap"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["series"],"properties":{"series":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":1000000},"lambda":{"type":"number","minimum":1,"default":50.0},"cp_threshold":{"type":"number","minimum":0,"maximum":1,"default":0.5},"min_gap":{"type":"integer","minimum":0,"maximum":1000000,"default":7},"max_run":{"type":"integer","minimum":1,"maximum":10000,"default":500}}}),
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
