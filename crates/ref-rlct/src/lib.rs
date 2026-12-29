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
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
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

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bic" => {
            let (ll, np, ns) = (
                num(input, "log_likelihood")?,
                num(input, "n_params")?,
                num(input, "n_samples")?,
            );
            if np < 0.0 || ns <= 0.0 {
                return Err(err("n_params >= 0 and n_samples > 0 required"));
            }
            Ok(serde_json::json!({"bic": -2.0 * ll + np * ns.ln()}))
        }
        "waic" => {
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
            for row in &ll {
                let mx = row.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let mean_exp = row.iter().map(|v| (v - mx).exp()).sum::<f64>() / row.len() as f64;
                lppd_sum += mean_exp.ln() + mx;
                let mean = row.iter().sum::<f64>() / row.len() as f64;
                p_sum +=
                    row.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / row.len() as f64;
            }
            Ok(serde_json::json!({"waic": -2.0 * (lppd_sum - p_sum)}))
        }
        "estimate_rlct" => {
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
            if losses.len() != ns.len() {
                return Err(err(
                    "train_losses_per_n and n_values must have the same length",
                ));
            }
            let y: Vec<f64> = losses.iter().map(|l| l.max(1e-300).ln()).collect();
            let x: Vec<f64> = ns.iter().map(|n| n.ln().ln()).collect();
            let xm = x.iter().sum::<f64>() / x.len() as f64;
            let ym = y.iter().sum::<f64>() / y.len() as f64;
            let var_x: f64 = x.iter().map(|v| (v - xm) * (v - xm)).sum();
            if var_x < 1e-15 {
                return Err(err("n_values have no variance in log(log(n)) space"));
            }
            let cov: f64 = x.iter().zip(&y).map(|(a, b)| (a - xm) * (b - ym)).sum();
            Ok(serde_json::json!({"lambda_rlct": cov / var_x}))
        }
        "free_energy" => {
            let n = num(input, "n")?;
            if n <= 1.0 {
                return Err(err("n must be > 1"));
            }
            if num(input, "lambda_rlct")? < 0.0 {
                return Err(err("lambda_rlct must be >= 0"));
            }
            let m = match input.get("m") {
                None => 1,
                Some(v) => v
                    .as_i64()
                    .filter(|m| *m >= 1)
                    .ok_or_else(|| err("m must be an integer >= 1"))?,
            };
            let mut fe = n * num(input, "L0")? + num(input, "lambda_rlct")? * n.ln();
            if m > 1 {
                if n <= std::f64::consts::E {
                    return Err(err("n must be > e when m > 1 (log(log(n)) undefined)"));
                }
                fe -= (m - 1) as f64 * n.ln().ln();
            }
            Ok(serde_json::json!({"free_energy": fe}))
        }
        "grokking_threshold" => {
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
            let layers: Vec<Vec<Vec<f64>>> = input["W_layers"]
                .as_array()
                .ok_or_else(|| err("W_layers required"))?
                .iter()
                .map(matrix)
                .collect::<Result<_, _>>()?;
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
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "rlct".to_string(),
        codon: "rl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference RLCT grokking organelle (ALGOS rlct_grokking.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "bic".to_string(),
                description: "Bayesian information criterion".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["log_likelihood", "n_params", "n_samples"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "waic".to_string(),
                description: "WAIC estimate".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["log_likelihoods"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "estimate_rlct".to_string(),
                description: "RLCT from losses vs n".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["losses", "n_values"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "free_energy".to_string(),
                description: "Free energy asymptotic".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["n", "L0", "lambda_rlct"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grokking_threshold".to_string(),
                description: "First n where generalize wins".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["lambda_memorize", "lambda_generalize", "n_train"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "activation_patterns".to_string(),
                description: "Distinct ReLU patterns".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W_layers", "x_samples"]}),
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
