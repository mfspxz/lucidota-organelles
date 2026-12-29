//! ref-diffusion (codon `df`) — exact port of
//! remote-migrations/diogenes/ALGOS/diffusion_forcing.py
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
        .map(|r| f64_list(r))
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

fn schedule(t: i64, kind: &str) -> Result<Vec<f64>, OrganelleError> {
    let clip = |v: f64| v.clamp(1e-9, 1.0);
    match kind {
        "cosine" => {
            let s = 0.008;
            let f: Vec<f64> = (0..=t)
                .map(|i| {
                    (((i as f64 / t as f64 + s) / (1.0 + s)) * std::f64::consts::PI / 2.0)
                        .cos()
                        .powi(2)
                })
                .collect();
            Ok(f.iter().map(|v| clip(v / f[0])).collect())
        }
        "linear" => {
            let mut out = vec![1.0];
            let mut prod = 1.0;
            for i in 0..t {
                let beta = if t == 1 {
                    0.0001
                } else {
                    0.0001 + (0.02 - 0.0001) * i as f64 / (t - 1) as f64
                };
                prod *= 1.0 - beta;
                out.push(clip(prod));
            }
            Ok(out)
        }
        _ => Err(err(format!(
            "Unknown schedule '{kind}'. Choose 'cosine' or 'linear'."
        ))),
    }
}
fn weighting(t: i64, alpha_bars: &[f64]) -> f64 {
    let ab = alpha_bars[t as usize].clamp(0.0, 1.0 - 1e-9);
    (ab / (1.0 - ab)).clamp(0.01, 100.0)
}
fn t_seq_of(input: &Value) -> Result<Vec<i64>, OrganelleError> {
    input["t_seq"]
        .as_array()
        .ok_or_else(|| err("t_seq required"))?
        .iter()
        .map(|v| v.as_i64().ok_or_else(|| err("t_seq integers required")))
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "schedule" => Ok(serde_json::json!({"alpha_bars": schedule(
            input["T"].as_i64().ok_or_else(|| err("T required"))?,
            input["schedule"].as_str().unwrap_or("cosine"))?})),
        "add_noise" => {
            let x0 = matrix(&input["x0"])?;
            let ts = t_seq_of(input)?;
            let ab = f64_list(&input["alpha_bars"])?;
            let eps = matrix(&input["epsilon"])?;
            if x0.len() != ts.len() {
                return Err(err(
                    "x0 and t_seq must have matching first-dimension length",
                ));
            }
            let mut noisy = Vec::new();
            for i in 0..x0.len() {
                if ts[i] < 0 || ts[i] as usize >= ab.len() {
                    return Err(err(format!(
                        "timesteps={} outside [0, {}]",
                        ts[i],
                        ab.len() - 1
                    )));
                }
                let a = ab[ts[i] as usize];
                noisy.push(
                    x0[i]
                        .iter()
                        .zip(&eps[i])
                        .map(|(x, e)| a.sqrt() * x + (1.0 - a).sqrt() * e)
                        .collect::<Vec<_>>(),
                );
            }
            Ok(serde_json::json!({"x_noisy": noisy, "epsilon": eps}))
        }
        "weighting" => {
            let t = input["t"].as_i64().ok_or_else(|| err("t required"))?;
            let ab = if input.get("alpha_bars").is_some() {
                f64_list(&input["alpha_bars"])?
            } else {
                schedule(
                    input["T"].as_i64().ok_or_else(|| err("T required"))?,
                    "cosine",
                )?
            };
            Ok(serde_json::json!({"lambda": weighting(t, &ab)}))
        }
        "loss" => {
            let x0 = matrix(&input["x0"])?;
            let pred = matrix(&input["eps_pred"])?;
            let ts = t_seq_of(input)?;
            let ab = f64_list(&input["alpha_bars"])?;
            let eps = matrix(&input["epsilon"])?;
            if x0.len() != pred.len() {
                return Err(err("x0 and eps_pred shape mismatch"));
            }
            let mut loss = 0.0;
            for i in 0..x0.len() {
                let diff: Vec<f64> = eps[i].iter().zip(&pred[i]).map(|(a, b)| a - b).collect();
                loss += weighting(ts[i], &ab) * dot(&diff, &diff);
            }
            Ok(serde_json::json!({"loss": loss}))
        }
        "sample_t" => {
            let n = input["N"].as_i64().ok_or_else(|| err("N required"))?;
            let t = input["T"].as_i64().ok_or_else(|| err("T required"))?;
            if t < 1 {
                return Err(err(format!("T={t} must be >= 1")));
            }
            let clean = input["clean_prefix"].as_i64().unwrap_or(0);
            if clean < 0 || clean > n {
                return Err(err(format!("clean_prefix={clean} must be in [0, {n}].")));
            }
            let draws: Vec<i64> = input["draws"]
                .as_array()
                .ok_or_else(|| err("draws required (numpy RNG supplied)"))?
                .iter()
                .map(|v| v.as_i64().ok_or_else(|| err("draws integers required")))
                .collect::<Result<_, _>>()?;
            let mut seq = vec![0i64; n as usize];
            for (i, d) in draws.iter().enumerate() {
                if clean as usize + i < seq.len() {
                    seq[clean as usize + i] = *d;
                }
            }
            Ok(serde_json::json!({"t_seq": seq}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "diffusion".to_string(),
        codon: "df".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference diffusion forcing organelle (ALGOS diffusion_forcing.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "schedule".to_string(),
                description: "Cosine/linear alpha_bars".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["T"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "add_noise".to_string(),
                description: "Noise sequence with supplied epsilon".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "t_seq", "alpha_bars", "epsilon"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "weighting".to_string(),
                description: "SNR weighting lambda".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["t", "T"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "loss".to_string(),
                description: "Diffusion forcing loss, supplied epsilon".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "eps_pred", "t_seq", "alpha_bars", "epsilon"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sample_t".to_string(),
                description: "Causal t_seq from supplied draws".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["N", "T", "draws"]}),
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
