//! ref-beta-record-linkage (codon `sa`) — Sadinle beta record linkage
//! core (cap313, wave7): Beta prior on the match probability theta,
//! conjugate Beta-Bernoulli posterior from labelled match/non-match
//! counts, posterior predictive, equal-tailed credible interval via
//! the regularized incomplete beta function (continued fraction +
//! bisection quantile), beta-binomial marginal likelihood, and field
//! evidence (m/u) combined against the beta prior predictive mean.
//! Acquired from unmapped
//! `algo:1b-bayesian-record-linkage-sadinle-2017-beta-record-linkage`.
//! Scope stated plainly: this is the exact conjugate/marginal core,
//! not Sadinle's full partition-prior MCMC sampler — no sampling is
//! silently invented. Fail-closed: alpha/beta <= 0 or non-finite,
//! negative/non-integer counts, level outside (0,1), m/u outside (0,1).
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave140: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave140: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave107: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_at(input, allowed, "input")
}
fn check_fields_at(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let o = input.as_object().ok_or_else(|| {
        err(format!(
            "{what}: expected object input, got {}",
            shape(input)
        ))
    })?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("{what}: unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn exact(v: &Value) -> Option<f64> {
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
fn pos(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    let x = exact(v).ok_or_else(|| err(format!("{what}: expected numeric, got {}", shape(v))))?;
    if !(x > 0.0 && x.is_finite()) {
        return Err(err(format!("{what}: finite >0 required")));
    }
    Ok(x)
}
fn prob(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    let x = exact(v).ok_or_else(|| err(format!("{what}: expected numeric, got {}", shape(v))))?;
    if !(x > 0.0 && x < 1.0) {
        return Err(err(format!("{what}: (0,1) exclusive required")));
    }
    Ok(x)
}
fn count(v: &Value, what: &str) -> Result<u64, OrganelleError> {
    v.as_u64()
        .filter(|u| *u <= 9_007_199_254_740_992)
        .ok_or_else(|| {
            err(format!(
                "{what}: expected non-negative integer <=2^53, got {}",
                shape(v)
            ))
        })
}
/// Lanczos log-gamma (g=7, 9 coefficients), reflection below 0.5.
pub fn lgamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.9999999999998099,
        676.5203681218851,
        -1259.1392167224028,
        771.3234287776531,
        -176.6150291621406,
        12.507343278686905,
        -0.13857109526572012,
        9.984369578019572e-6,
        1.5056327351493116e-7,
    ];
    if x < 0.5 {
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - lgamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}
pub fn lbeta(a: f64, b: f64) -> f64 {
    lgamma(a) + lgamma(b) - lgamma(a + b)
}
fn betacf(a: f64, b: f64, x: f64) -> f64 {
    // Lentz continued fraction
    let (mut c, mut d) = (1.0f64, 1.0 - (a + b) * x / (a + 1.0));
    if d.abs() < 1e-300 {
        d = 1e-300;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=500u32 {
        let m = m as f64;
        for aa in [
            m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m)),
            -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0)),
        ] {
            d = 1.0 + aa * d;
            if d.abs() < 1e-300 {
                d = 1e-300;
            }
            c = 1.0 + aa / c;
            if c.abs() < 1e-300 {
                c = 1e-300;
            }
            d = 1.0 / d;
            h *= d * c;
            if (d * c - 1.0).abs() < 3e-14 {
                return h;
            }
        }
    }
    h
}
/// Regularized incomplete beta I_x(a,b) = Beta CDF.
pub fn beta_cdf(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = (lgamma(a + b) - lgamma(a) - lgamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        bt * betacf(a, b, x) / a
    } else {
        1.0 - bt * betacf(b, a, 1.0 - x) / b
    }
}
/// Inverse standard normal CDF (Acklam rational approximation).
fn normsinv(p: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285984469534e+02,
        1.383_577_518_672_69e2,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    let plow = 0.02425;
    if p < plow {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - plow {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}
pub fn beta_quantile(p: f64, a: f64, b: f64) -> f64 {
    // Wave107: for large a,b the continued-fraction CDF suffers
    // catastrophic lgamma cancellation (Beta(1e12,1e12) lower CI bound
    // landed above the mean). Cornish-Fisher expansion about the mean
    // is accurate to O(1/a) there.
    if a >= 1000.0 && b >= 1000.0 && p > 0.0 && p < 1.0 {
        let s = a + b;
        let mean = a / s;
        let var = a * b / (s * s * (s + 1.0));
        let sd = var.sqrt();
        let skew = 2.0 * (b - a) * (s + 1.0).sqrt() / ((s + 2.0) * (a * b).sqrt());
        let kurt = 6.0 * ((a - b) * (a - b) * (s + 1.0) - a * b * (s + 2.0))
            / (a * b * (s + 2.0) * (s + 3.0));
        let z = normsinv(p);
        let w = z + skew * (z * z - 1.0) / 6.0 + kurt * (z * z * z - 3.0 * z) / 24.0
            - skew * skew * (2.0 * z * z * z - 5.0 * z) / 36.0;
        return (mean + sd * w).clamp(0.0, 1.0);
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if beta_cdf(mid, a, b) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}
pub fn posterior(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["alpha", "beta", "matches", "nonmatches", "level"])?;
    let level = match input.get("level") {
        Some(v) => prob(v, "level")?,
        None => 0.95,
    };
    let a0 = pos(field(input, "alpha")?, "alpha")?;
    let b0 = pos(field(input, "beta")?, "beta")?;
    let m = count(field(input, "matches")?, "matches")? as f64;
    let n = count(field(input, "nonmatches")?, "nonmatches")? as f64;
    let (a, b) = (a0 + m, b0 + n);
    if !(a.is_finite() && b.is_finite() && (a + b).is_finite()) || a > 1e15 || b > 1e15 {
        return Err(err(
            "posterior parameters too large (finite <=1e15 required)",
        ));
    }
    let mean = a / (a + b);
    let var = a * b / ((a + b).powi(2) * (a + b + 1.0));
    let tail = (1.0 - level) / 2.0;
    let ci = [beta_quantile(tail, a, b), beta_quantile(1.0 - tail, a, b)];
    let median = beta_quantile(0.5, a, b);
    if !(mean.is_finite()
        && var.is_finite()
        && median.is_finite()
        && ci.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x))
        && ci[0] <= ci[1])
    {
        return Err(err("posterior result non-finite"));
    }
    Ok(serde_json::json!({"prior_alpha": a0, "prior_beta": b0,
        "matches": m, "nonmatches": n,
        "posterior_alpha": a, "posterior_beta": b,
        "posterior_mean": mean, "predictive_match_prob": mean,
        "posterior_mode": if a > 1.0 && b > 1.0 { serde_json::json!((a - 1.0) / (a + b - 2.0)) } else { Value::Null },
        "posterior_variance": var, "posterior_sd": var.sqrt(),
        "level": level,
        "credible_interval": ci,
        "median": median,
        "scope": "exact Beta-Bernoulli conjugate core; not the full partition-prior MCMC sampler"}))
}
pub fn evidence(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(
        input,
        &["alpha", "beta", "fields", "trials", "batch_matches"],
    )?;
    // present optionals validated before required fields (no masking)
    let batch = match (input.get("trials"), input.get("batch_matches")) {
        (Some(t), Some(k)) => Some((count(t, "trials")?, count(k, "batch_matches")?)),
        (Some(t), None) => {
            count(t, "trials")?;
            return Err(err("trials and batch_matches must be given together"));
        }
        (None, Some(k)) => {
            count(k, "batch_matches")?;
            return Err(err("trials and batch_matches must be given together"));
        }
        (None, None) => None,
    };
    let a = pos(field(input, "alpha")?, "alpha")?;
    let b = pos(field(input, "beta")?, "beta")?;
    let fields = field(input, "fields")?.as_array().ok_or_else(|| {
        err(format!(
            "fields: expected array, got {}",
            shape(&input["fields"])
        ))
    })?;
    if fields.is_empty() || fields.len() > 100_000 {
        return Err(err("fields: 1..=100000 required"));
    }
    // Wave107: total name text budget on borrowed strings, before
    // cloning names into the seen set / output rows.
    let total_name_bytes: usize = fields
        .iter()
        .map(|f| f["name"].as_str().map_or(0, |n| n.len()))
        .sum();
    if total_name_bytes > 10_000_000 {
        return Err(err("fields: total name text exceeds 10000000 bytes"));
    }
    let mut log_lr = 0.0f64;
    let mut rows = Vec::with_capacity(fields.len());
    let mut seen = std::collections::HashSet::new();
    for (fi, f) in fields.iter().enumerate() {
        check_fields_at(f, &["name", "m", "u", "agree"], &format!("fields[{fi}]"))?;
        let name_v = field(f, "name")
            .map_err(|_| err(format!("fields[{fi}].name: missing required field")))?;
        let name = name_v.as_str().ok_or_else(|| {
            err(format!(
                "fields[{fi}].name: expected string, got {}",
                shape(name_v)
            ))
        })?;
        if !canonical(name) || !seen.insert(name.to_string()) {
            return Err(err(format!(
                "fields[{fi}].name: non-blank, unpadded, unique, no invisible required"
            )));
        }
        let m = prob(
            field(f, "m").map_err(|_| err(format!("fields[{fi}].m: missing required field")))?,
            &format!("fields[{fi}].m"),
        )?;
        let u = prob(
            field(f, "u").map_err(|_| err(format!("fields[{fi}].u: missing required field")))?,
            &format!("fields[{fi}].u"),
        )?;
        let agree_v = field(f, "agree")
            .map_err(|_| err(format!("fields[{fi}].agree: missing required field")))?;
        let agree = agree_v.as_bool().ok_or_else(|| {
            err(format!(
                "fields[{fi}].agree: expected boolean, got {}",
                shape(agree_v)
            ))
        })?;
        let lr = if agree { m / u } else { (1.0 - m) / (1.0 - u) };
        if !lr.is_finite() {
            return Err(err("fields[]: likelihood ratio overflow"));
        }
        log_lr += lr.ln();
        if !log_lr.is_finite() {
            return Err(err("log likelihood ratio overflow"));
        }
        rows.push(serde_json::json!({"name": name, "agree": agree, "likelihood_ratio": lr}));
    }
    // Beta-binomial marginal for an optional labelled batch.
    let marginal = match batch {
        Some((t, k)) => {
            if k > t {
                return Err(err("batch_matches must be <= trials"));
            }
            let log_c =
                lgamma(t as f64 + 1.0) - lgamma(k as f64 + 1.0) - lgamma((t - k) as f64 + 1.0);
            let lm = log_c + lbeta(a + k as f64, b + (t - k) as f64) - lbeta(a, b);
            if !lm.is_finite() {
                return Err(err("beta-binomial marginal non-finite"));
            }
            serde_json::json!({"trials": t, "batch_matches": k,
                "log_marginal": lm, "marginal": lm.exp()})
        }
        None => Value::Null,
    };
    let mx = a.max(b);
    let prior = (a / mx) / ((a / mx) + (b / mx));
    let log_odds = a.ln() - b.ln() + log_lr;
    let posterior = if log_odds >= 0.0 {
        1.0 / (1.0 + (-log_odds).exp())
    } else {
        log_odds.exp() / (1.0 + log_odds.exp())
    };
    if !(prior.is_finite() && posterior.is_finite()) {
        return Err(err("evidence result non-finite"));
    }
    let lr_exp = log_lr.exp();
    Ok(serde_json::json!({"alpha": a, "beta": b,
        "prior_predictive_match_prob": prior, "fields": rows,
        "log_likelihood_ratio": log_lr,
        "likelihood_ratio": if lr_exp.is_finite() { serde_json::json!(lr_exp) } else { Value::Null },
        "posterior_match_prob": posterior,
        "beta_binomial": marginal,
        "assumption": "fields conditionally independent given match status; theta integrated only via prior predictive mean for the pair, exactly via beta-binomial for the batch"}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "posterior" => posterior(input),
        "evidence" => evidence(input),
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "beta-record-linkage".to_string(), codon: "sa".to_string(),
        version: "1.0.0".to_string(), description: "Sadinle beta record linkage conjugate core: Beta posterior/predictive/credible interval, beta-binomial marginal, m/u field evidence".to_string(),
        contracts: vec![Contract { op: "posterior".to_string(), description: "Beta-Bernoulli conjugate posterior with credible interval and predictive".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["alpha","beta","matches","nonmatches"],"properties":{"alpha":{"description":"finite > 0","type":"number","minimum":0},"beta":{"description":"finite > 0","type":"number","minimum":0},"matches":{"type":"integer","minimum":0,"maximum":9007199254740992u64},"nonmatches":{"type":"integer","minimum":0,"maximum":9007199254740992u64},"level":{"description":"(0,1) exclusive","type":"number","minimum":0,"maximum":1,"default":0.95}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "evidence".to_string(), description: "Field m/u likelihood ratio against beta prior predictive + beta-binomial batch marginal".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["alpha","beta","fields"],"properties":{"alpha":{"description":"finite > 0","type":"number","minimum":0},"beta":{"description":"finite > 0","type":"number","minimum":0},"fields":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["name","m","u","agree"],"properties":{"name":{"description":"unique canonical name, no control/invisible; total name text <= 10000000 bytes","type":"string","minLength":1,"maxLength":4096},"m":{"description":"(0,1) exclusive","type":"number","minimum":0,"maximum":1},"u":{"description":"(0,1) exclusive","type":"number","minimum":0,"maximum":1},"agree":{"type":"boolean"}}}},"trials":{"description":"trials and batch_matches must be given together, batch_matches <= trials","type":"integer","minimum":0,"maximum":9007199254740992u64},"batch_matches":{"type":"integer","minimum":0,"maximum":9007199254740992u64}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn approx(x: f64, y: f64) {
        assert!((x - y).abs() < 1e-10, "{x} vs {y}");
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn conjugate_exact() {
        let o = posterior(&serde_json::json!({"alpha":1.0,"beta":1.0,"matches":3,"nonmatches":1}))
            .unwrap();
        approx(o["posterior_alpha"].as_f64().unwrap(), 4.0);
        approx(o["posterior_mean"].as_f64().unwrap(), 4.0 / 6.0);
        approx(o["posterior_mode"].as_f64().unwrap(), 0.75);
        let ci = o["credible_interval"].as_array().unwrap();
        assert!(ci[0].as_f64().unwrap() < 4.0 / 6.0 && ci[1].as_f64().unwrap() > 4.0 / 6.0);
        // CI endpoints are true quantiles of Beta(4,2)
        approx(beta_cdf(ci[0].as_f64().unwrap(), 4.0, 2.0), 0.025);
        approx(beta_cdf(ci[1].as_f64().unwrap(), 4.0, 2.0), 0.975);
    }
    #[test]
    fn symmetric_median_and_cdf() {
        approx(beta_quantile(0.5, 2.0, 2.0), 0.5);
        approx(beta_cdf(0.5, 2.0, 2.0), 0.5);
        approx(beta_cdf(0.3, 1.0, 1.0), 0.3); // uniform
        approx(beta_cdf(0.5, 1.0, 3.0), 0.875);
    } // 1-(1-x)^3
    #[test]
    fn beta_binomial_uniform_is_one_over_n_plus_1() {
        // alpha=beta=1: P(K=k) = 1/(n+1) for every k (classic identity)
        for k in 0..=5u64 {
            let o = evidence(&serde_json::json!({"alpha":1.0,"beta":1.0,
                "fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}],
                "trials":5,"batch_matches":k}))
            .unwrap();
            approx(o["beta_binomial"]["marginal"].as_f64().unwrap(), 1.0 / 6.0);
        }
    }
    #[test]
    fn evidence_exact() {
        // prior predictive 1/(1+9)=0.1; LR 90 * (0.2/0.8)=22.5; odds=0.1/0.9*22.5=2.5
        let o = evidence(&serde_json::json!({"alpha":1.0,"beta":9.0,"fields":[
            {"name":"surname","m":0.9,"u":0.01,"agree":true},
            {"name":"city","m":0.8,"u":0.2,"agree":false}]}))
        .unwrap();
        approx(o["likelihood_ratio"].as_f64().unwrap(), 22.5);
        approx(o["posterior_match_prob"].as_f64().unwrap(), 2.5 / 3.5);
    }
    #[test]
    fn lgamma_known() {
        approx(lgamma(5.0), 24f64.ln());
        approx(lgamma(0.5), (std::f64::consts::PI.sqrt()).ln());
    }
    #[test]
    fn fail_closed() {
        assert!(
            posterior(&serde_json::json!({"alpha":0.0,"beta":1.0,"matches":0,"nonmatches":0}))
                .is_err()
        );
        assert!(posterior(
            &serde_json::json!({"alpha":1.0,"beta":1.0,"matches":-1,"nonmatches":0})
        )
        .is_err());
        assert!(posterior(
            &serde_json::json!({"alpha":1.0,"beta":1.0,"matches":0,"nonmatches":0,"level":1.0})
        )
        .is_err());
        assert!(evidence(&serde_json::json!({"alpha":1.0,"beta":1.0,"fields":[]})).is_err());
        assert!(evidence(&serde_json::json!({"alpha":1.0,"beta":1.0,
            "fields":[{"name":"x","m":1.0,"u":0.1,"agree":true}]}))
        .is_err());
        assert!(evidence(&serde_json::json!({"alpha":1.0,"beta":1.0,
            "fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}],"trials":2}))
        .is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
