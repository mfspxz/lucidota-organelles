//! ref-rlct (codon `rl`) — exact port of
//! remote-migrations/diogenes/ALGOS/rlct_grokking.py
//! (batch7 lane X). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required (integers <=2^53)"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number, integers <=2^53)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 rows"));
    }
    let mut total = 0usize;
    for r in rows {
        let r = r
            .as_array()
            .ok_or_else(|| err("matrix (array of number arrays) required"))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    rows.iter().map(f64_list).collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            let _ = k;
            return Err(err("unknown field"));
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bic" => {
            check_fields(input, &["log_likelihood", "n_params", "n_samples"])?;
            let (ll, np, ns) = (
                num(input, "log_likelihood")?,
                num(input, "n_params")?,
                num(input, "n_samples")?,
            );
            // Wave111: parameter/sample counts are integers;
            // fractional counts produced a BIC for a fractional model.
            if np < 0.0 || ns < 1.0 || np.fract() != 0.0 || ns.fract() != 0.0 {
                return Err(err(
                    "n_params integer >= 0 and n_samples integer >= 1 required",
                ));
            }
            let mut bic = -2.0 * ll + np * ns.ln();
            if !bic.is_finite() {
                // Scaled fallback: np*ln(ns) overflowed although the
                // cancelling bic itself is finite.
                let s = ll.abs().max(np).max(1.0);
                bic = s * (-2.0 * (ll / s) + (np / s) * ns.ln());
            }
            if !bic.is_finite() {
                return Err(err("bic overflow: non-finite output"));
            }
            Ok(serde_json::json!({"bic": nz(bic)}))
        }
        "waic" => {
            check_fields(input, &["log_likelihoods"])?;
            let ll = matrix(&input["log_likelihoods"])?;
            if ll.is_empty()
                || ll.iter().any(|r| r.is_empty())
                || ll.iter().any(|r| r.len() != ll[0].len())
            {
                return Err(err(
                    "log_likelihoods must be non-empty rows of equal length",
                ));
            }
            let (mut lppd_sum, mut p_sum) = (0.0, 0.0);
            let mut terms: Vec<f64> = Vec::new();
            for row in &ll {
                let mx = row.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let mean_exp = row.iter().map(|v| (v - mx).exp()).sum::<f64>() / row.len() as f64;
                let lppd = mean_exp.ln() + mx;
                lppd_sum += lppd;
                // shift by first element: raw sum overflows at 1e308 scale
                let d: Vec<f64> = row.iter().map(|v| v - row[0]).collect();
                let mean_d = d.iter().sum::<f64>() / d.len() as f64;
                let mut p =
                    d.iter().map(|v| (v - mean_d) * (v - mean_d)).sum::<f64>() / d.len() as f64;
                if !p.is_finite() {
                    // Scaled variance: sum of squares overflowed although
                    // the mean variance itself is finite.
                    let scale = row.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
                    if scale > 0.0 && scale.is_finite() {
                        let scaled: Vec<f64> = row.iter().map(|v| v / scale).collect();
                        let mean_s = scaled.iter().sum::<f64>() / scaled.len() as f64;
                        let var_s = scaled
                            .iter()
                            .map(|v| (v - mean_s) * (v - mean_s))
                            .sum::<f64>()
                            / scaled.len() as f64;
                        p = (scale * var_s.sqrt()).powi(2);
                    }
                }
                p_sum += p;
                terms.push(lppd - p);
            }
            let mut waic = -2.0 * (lppd_sum - p_sum);
            if !waic.is_finite() && terms.iter().all(|x| x.is_finite()) {
                let s = terms.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
                if s > 0.0 {
                    waic = -2.0 * s * terms.iter().map(|x| x / s).sum::<f64>();
                }
            }
            if !waic.is_finite() {
                return Err(err("waic overflow: non-finite output"));
            }
            Ok(serde_json::json!({"waic": nz(waic)}))
        }
        "estimate_rlct" => {
            check_fields(input, &["losses", "n_values"])?;
            let losses = f64_list(&input["losses"])?;
            let ns = f64_list(&input["n_values"])?;
            if ns.iter().any(|n| *n <= std::f64::consts::E) {
                return Err(err(
                    "all n_values must be > e for log(log(n)) to be positive",
                ));
            }
            if losses.iter().any(|l| *l <= 0.0) {
                return Err(err("all losses must be > 0"));
            }
            if losses.len() < 2 {
                return Err(err("at least two loss/n points required"));
            }
            if losses.len() != ns.len() {
                return Err(err(
                    "train_losses_per_n and n_values must have the same length",
                ));
            }
            // Wave111: clamping losses to 1e-300 before ln flipped the
            // slope sign for genuine sub-1e-300 losses (ln is finite
            // for every positive f64).
            let y: Vec<f64> = losses.iter().map(|l| l.ln()).collect();
            let x: Vec<f64> = ns.iter().map(|n| n.ln().ln()).collect();
            let xm = x.iter().sum::<f64>() / x.len() as f64;
            let ym = y.iter().sum::<f64>() / y.len() as f64;
            let var_x: f64 = x.iter().map(|v| (v - xm) * (v - xm)).sum();
            if var_x < 1e-15 {
                return Err(err("n_values have no variance in log(log(n)) space"));
            }
            let cov: f64 = x.iter().zip(&y).map(|(a, b)| (a - xm) * (b - ym)).sum();
            let lambda = cov / var_x;
            if !lambda.is_finite() {
                return Err(err("lambda_rlct overflow: non-finite output"));
            }
            Ok(serde_json::json!({"lambda_rlct": nz(lambda)}))
        }
        "free_energy" => {
            check_fields(input, &["n", "L0", "lambda_rlct", "m"])?;
            // Optional first: mistyped m not masked by malformed n/L0.
            let m_opt = match input.get("m") {
                None => None,
                Some(v) => Some(
                    v.as_i64()
                        .filter(|m| *m >= 1)
                        .ok_or_else(|| err("m must be an integer >= 1"))?,
                ),
            };
            let n = num(input, "n")?;
            if n <= 1.0 {
                return Err(err("n must be > 1"));
            }
            if num(input, "lambda_rlct")? < 0.0 {
                return Err(err("lambda_rlct must be >= 0"));
            }
            let m = m_opt.unwrap_or(1);
            let mut fe = n * num(input, "L0")? + num(input, "lambda_rlct")? * n.ln();
            if m > 1 {
                if n <= std::f64::consts::E {
                    return Err(err("n must be > e when m > 1 (log(log(n)) undefined)"));
                }
                fe -= (m - 1) as f64 * n.ln().ln();
            }
            if !fe.is_finite() {
                // Factored fallback: n*L0 / lambda*ln(n) overflowed
                // although their cancelling sum is finite.
                let corr = if m > 1 {
                    ((m - 1) as f64 / n) * n.ln().ln()
                } else {
                    0.0
                };
                fe = n * (num(input, "L0")? + (num(input, "lambda_rlct")? / n) * n.ln() - corr);
            }
            if !fe.is_finite() {
                return Err(err("free_energy overflow: non-finite output"));
            }
            Ok(serde_json::json!({"free_energy": nz(fe)}))
        }
        "grokking_threshold" => {
            check_fields(input, &["lambda_memorize", "lambda_generalize", "n_train"])?;
            let lam_mem = num(input, "lambda_memorize")?;
            let lam_gen = num(input, "lambda_generalize")?;
            let n_train = input["n_train"]
                .as_i64()
                .ok_or_else(|| err("n_train required"))?;
            if lam_mem < 0.0 || !(2..=10_000_000).contains(&n_train) {
                return Err(err(
                    "lambda_memorize >= 0 and 2 <= n_train <= 10000000 required",
                ));
            }
            if lam_gen <= lam_mem {
                return Err(err("lambda_generalize must be > lambda_memorize \
                    for a grokking crossing to exist."));
            }
            let mut found = n_train;
            for n in 2..=n_train {
                let nf = n as f64;
                let fe_diff = lam_gen * nf.ln() - (nf * 0.05 + lam_mem * nf.ln());
                if fe_diff < 0.0 {
                    found = n;
                    break;
                }
            }
            Ok(serde_json::json!({"threshold": found}))
        }
        "activation_patterns" => {
            check_fields(input, &["W_layers", "x_samples"])?;
            let layers_raw = input["W_layers"]
                .as_array()
                .ok_or_else(|| err("W_layers required"))?;
            // Aggregate element cap from borrowed shape before converting
            // any layer (mistyped elements must not mask the cap).
            let mut agg = 0usize;
            for layer in layers_raw {
                let rows = layer
                    .as_array()
                    .ok_or_else(|| err("matrix (array of number arrays) required"))?;
                for r in rows {
                    let r = r
                        .as_array()
                        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
                    agg = agg.saturating_add(r.len());
                    if agg > 100_000 {
                        return Err(err("W_layers exceeds 100000 elements"));
                    }
                }
            }
            let layers: Vec<Vec<Vec<f64>>> =
                layers_raw.iter().map(matrix).collect::<Result<_, _>>()?;
            let samples = matrix(&input["x_samples"])?;
            if layers.is_empty()
                || layers.iter().any(|w| {
                    w.is_empty() || w.iter().any(|r| r.is_empty() || r.len() != w[0].len())
                })
            {
                return Err(err(
                    "W_layers must be non-empty layers of equal-length rows",
                ));
            }
            if samples.is_empty() || samples.iter().any(|r| r.is_empty()) {
                return Err(err("x_samples must be non-empty rows"));
            }
            let layer_elems: usize = layers
                .iter()
                .map(|w| w.iter().map(|r| r.len()).sum::<usize>())
                .sum();
            if layer_elems > 100_000 {
                return Err(err("W_layers exceeds 100000 elements"));
            }
            let sig_len: usize = layers.iter().map(|w| w.len()).sum();
            if (samples.len() as u128).pow(2) * sig_len as u128 > 10_000_000 {
                return Err(err("work cap: samples^2 * pattern length exceeds 10000000"));
            }
            // shape chain: each layer row length must match incoming width
            let mut width = samples.first().map_or(0, |r| r.len());
            if samples.iter().any(|r| r.len() != width) {
                return Err(err("x_samples rows must have equal length"));
            }
            for w in &layers {
                if !samples.is_empty() && w[0].len() != width {
                    return Err(err("W_layers shape does not match input width"));
                }
                width = w.len();
            }
            let mut patterns: Vec<Vec<i64>> = Vec::new();
            for xi in &samples {
                let mut h = xi.clone();
                let mut sig = Vec::new();
                for w in &layers {
                    let pre = matvec(w, &h);
                    // Wave111: inf/NaN pre-activations were silently
                    // counted as patterns (inf > 0, NaN > 0 false).
                    if pre.iter().any(|v| !v.is_finite()) {
                        return Err(err("activation not finite"));
                    }
                    sig.extend(pre.iter().map(|v| i64::from(*v > 0.0)));
                    h = pre
                        .iter()
                        .map(|v| if *v > 0.0 { *v } else { 0.0 })
                        .collect();
                }
                if !patterns.contains(&sig) {
                    patterns.push(sig);
                }
            }
            Ok(serde_json::json!({"count": patterns.len()}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "rlct".to_string(),
        codon: "rl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference RLCT grokking organelle (ALGOS rlct_grokking.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "bic".to_string(),
                description: "Bayesian information criterion".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["log_likelihood","n_params","n_samples"],"properties":{"log_likelihood":{"type":"number"},"n_params":{"type":"integer","minimum":0},"n_samples":{"type":"integer","minimum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "waic".to_string(),
                description: "WAIC estimate".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["log_likelihoods"],"properties":{"log_likelihoods":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "estimate_rlct".to_string(),
                description: "RLCT from losses vs n".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["losses","n_values"],"properties":{"losses":{"type":"array","minItems":2,"maxItems":100000,"items":{"type":"number","minimum":0}},"n_values":{"type":"array","minItems":2,"maxItems":100000,"items":{"type":"number","minimum":std::f64::consts::E}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "free_energy".to_string(),
                description: "Free energy asymptotic".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","L0","lambda_rlct"],"properties":{"n":{"type":"number","minimum":1},"L0":{"type":"number"},"lambda_rlct":{"type":"number","minimum":0},"m":{"type":"integer","minimum":1,"default":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grokking_threshold".to_string(),
                description: "First n where generalize wins".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["lambda_memorize","lambda_generalize","n_train"],"properties":{"lambda_memorize":{"type":"number","minimum":0},"lambda_generalize":{"type":"number","minimum":0},"n_train":{"type":"integer","minimum":2,"maximum":10000000}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "activation_patterns".to_string(),
                description: "Distinct ReLU patterns".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["W_layers","x_samples"],"properties":{"W_layers":{"type":"array","minItems":1,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}},"x_samples":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}}),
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
