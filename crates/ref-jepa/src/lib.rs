//! ref-jepa (codon `je`) — exact port of
//! remote-migrations/diogenes/ALGOS/jepa_energy.py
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

fn normalize(v: Vec<f64>) -> Vec<f64> {
    let n = norm(&v);
    if n < 1e-12 {
        v
    } else {
        v.iter().map(|x| x / n).collect()
    }
}
fn check_linear(w: &[Vec<f64>], inp_len: usize, what: &str) -> Result<(), OrganelleError> {
    if w.iter().any(|r| r.len() != inp_len) {
        return Err(err(format!("{what} rows must match input length")));
    }
    Ok(())
}
fn encoder(input: &Value, x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let w = matrix(&input["W_enc"])?;
    check_linear(&w, x.len(), "W_enc")?;
    let mut s = matvec(&w, x);
    if input.get("b_enc").is_some() {
        let b = f64_list(&input["b_enc"])?;
        if b.len() != s.len() {
            return Err(err("b_enc length must match W_enc rows"));
        }
        for i in 0..s.len() {
            s[i] += b[i];
        }
    }
    Ok(normalize(s))
}
fn predictor(input: &Value, s_y: &[f64], z: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let w = matrix(&input["W_pred"])?;
    let inp: Vec<f64> = s_y.iter().chain(z).cloned().collect();
    check_linear(&w, inp.len(), "W_pred")?;
    let mut p = matvec(&w, &inp);
    if input.get("b_pred").is_some() {
        let b = f64_list(&input["b_pred"])?;
        if b.len() != p.len() {
            return Err(err("b_pred length must match W_pred rows"));
        }
        for i in 0..p.len() {
            p[i] += b[i];
        }
    }
    Ok(normalize(p))
}
fn energy(input: &Value, x: &[f64], y: &[f64], z: &[f64]) -> Result<f64, OrganelleError> {
    let s_x = encoder(input, x)?;
    let s_y = encoder(input, y)?;
    let p = predictor(input, &s_y, z)?;
    if s_x.len() != p.len() {
        return Err(err("encoder and predictor output lengths must match"));
    }
    Ok(s_x.iter().zip(&p).map(|(a, b)| (a - b) * (a - b)).sum())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "encoder" => Ok(serde_json::json!({"s":
            encoder(input, &f64_list(&input["x"])?)?})),
        "predictor" => Ok(serde_json::json!({"p": predictor(input,
            &f64_list(&input["s_y"])?, &f64_list(&input["z"])?)?})),
        "energy" => Ok(serde_json::json!({"energy": energy(input,
            &f64_list(&input["x"])?, &f64_list(&input["y"])?,
            &f64_list(&input["z"])?)?})),
        "loss_batch" => {
            let (x, y, z) = (
                matrix(&input["X"])?,
                matrix(&input["Y"])?,
                matrix(&input["Z"])?,
            );
            if x.is_empty() || y.len() != x.len() || z.len() != x.len() {
                return Err(err("X/Y/Z must be non-empty and equal length"));
            }
            let mut total = 0.0;
            for i in 0..x.len() {
                total += energy(input, &x[i], &y[i], &z[i])?;
            }
            Ok(serde_json::json!({"loss": total / x.len() as f64}))
        }
        "collapse_check" => {
            let samples = matrix(&input["X_samples"])?;
            if samples.is_empty() {
                return Err(err("X_samples must be non-empty"));
            }
            let reps: Vec<Vec<f64>> = samples
                .iter()
                .map(|x| encoder(input, x))
                .collect::<Result<_, _>>()?;
            let d = reps.first().map_or(0, |r| r.len());
            if d == 0 {
                return Err(err("encoder output must be non-empty"));
            }
            let mean_var = (0..d)
                .map(|j| {
                    let mean = reps.iter().map(|r| r[j]).sum::<f64>() / reps.len() as f64;
                    reps.iter()
                        .map(|r| (r[j] - mean) * (r[j] - mean))
                        .sum::<f64>()
                        / reps.len() as f64
                })
                .sum::<f64>()
                / d as f64;
            Ok(serde_json::json!({"mean_var": mean_var,
                "collapsed": mean_var < 0.01}))
        }
        "vicreg" => {
            let z1 = matrix(&input["Z1"])?;
            let z2 = matrix(&input["Z2"])?;
            let (batch, d) = (z1.len() as f64, z1.first().map_or(0, |r| r.len()));
            if z1.len() < 2
                || d == 0
                || z2.len() != z1.len()
                || z1.iter().chain(&z2).any(|r| r.len() != d)
            {
                return Err(err("Z1/Z2 must share shape, batch >= 2, dim >= 1"));
            }
            if num_or(input, "lambda_var", 25.0)? < 0.0 || num_or(input, "lambda_cov", 1.0)? < 0.0 {
                return Err(err("lambda_var/lambda_cov must be >= 0"));
            }
            let var_term = |z: &[Vec<f64>]| -> f64 {
                (0..d)
                    .map(|j| {
                        let mean = z.iter().map(|r| r[j]).sum::<f64>() / batch;
                        let var =
                            z.iter().map(|r| (r[j] - mean) * (r[j] - mean)).sum::<f64>() / batch;
                        (1.0 - (var + 0.0001).sqrt()).max(0.0)
                    })
                    .sum::<f64>()
                    / d as f64
            };
            let cov_term = |z: &[Vec<f64>]| -> f64 {
                let means: Vec<f64> = (0..d)
                    .map(|j| z.iter().map(|r| r[j]).sum::<f64>() / batch)
                    .collect();
                let mut s = 0.0;
                for i in 0..d {
                    for j in 0..d {
                        if i != j {
                            let cov = z
                                .iter()
                                .map(|r| (r[i] - means[i]) * (r[j] - means[j]))
                                .sum::<f64>()
                                / (batch - 1.0);
                            s += cov * cov;
                        }
                    }
                }
                s / d as f64
            };
            let var_loss = var_term(&z1) + var_term(&z2);
            let cov_loss = cov_term(&z1) + cov_term(&z2);
            Ok(serde_json::json!({"loss":
                num_or(input, "lambda_var", 25.0)? * var_loss
                + num_or(input, "lambda_cov", 1.0)? * cov_loss,
                "var_loss": var_loss, "cov_loss": cov_loss}))
        }
        "init" => Err(err(
            "numpy default_rng init not ported; supply explicit W_enc/W_pred",
        )),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "jepa".to_string(),
        codon: "je".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference JEPA energy organelle (ALGOS jepa_energy.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "encoder".to_string(),
                description: "Normalized linear encoder".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "W_enc"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "predictor".to_string(),
                description: "Normalized predictor on [s_y; z]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["s_y", "z", "W_pred"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "energy".to_string(),
                description: "JEPA energy ||s_x - p_hat||^2".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "y", "z", "W_enc", "W_pred"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "loss_batch".to_string(),
                description: "Mean batch energy".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["X", "Y", "Z", "W_enc", "W_pred"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "collapse_check".to_string(),
                description: "Mean rep variance + collapsed flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W_enc", "X_samples"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "vicreg".to_string(),
                description: "VICReg variance+covariance regularizer".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["Z1", "Z2"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "init".to_string(),
                description: "numpy RNG init (rejected)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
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
