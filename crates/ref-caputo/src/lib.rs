//! ref-caputo (codon `cp`) — exact port of
//! remote-migrations/diogenes/ALGOS/caputo_fractional.py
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

fn gamma_lanczos(z0: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if z0 < 0.5 {
        return std::f64::consts::PI
            / ((std::f64::consts::PI * z0).sin() * gamma_lanczos(1.0 - z0));
    }
    let z = z0 - 1.0;
    let mut x = C[0];
    for (i, &coefficient) in C.iter().enumerate().skip(1) {
        x += coefficient / (z + i as f64);
    }
    let t = z + 7.5;
    (2.0 * std::f64::consts::PI).sqrt() * t.powf(z + 0.5) * (-t).exp() * x
}
fn decay(t: &[f64], alpha: f64, scale: f64) -> Vec<f64> {
    let g = gamma_lanczos(alpha);
    t.iter().map(|&x| scale * x.powf(alpha - 1.0) / g).collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gamma" => Ok(serde_json::json!({"gamma": gamma_lanczos(num(input, "z")?)})),
        "derivative" => {
            let f = f64_list(&input["f"])?;
            let t = f64_list(&input["t"])?;
            let alpha = num(input, "alpha")?;
            if f.len() != t.len() {
                return Err(err("f and t must match"));
            }
            let prefactor = 1.0 / gamma_lanczos(1.0 - alpha);
            let mut result = vec![0.0; f.len()];
            for k in 1..f.len() {
                let mut acc = 0.0;
                for j in 0..k {
                    let dt = t[j + 1] - t[j];
                    let f_prime = (f[j + 1] - f[j]) / dt;
                    let t_mid = 0.5 * (t[j] + t[j + 1]);
                    acc += f_prime * (t[k] - t_mid).powf(-alpha) * dt;
                }
                result[k] = prefactor * acc;
            }
            Ok(serde_json::json!({"derivative": result}))
        }
        "decay" => Ok(serde_json::json!({"decay":
            decay(&f64_list(&input["t"])?, num(input, "alpha")?,
                  num_or(input, "scale", 1.0)?)})),
        "ssm_step" => {
            let hist = matrix(&input["h_history"])?;
            let x = f64_list(&input["x"])?;
            let alpha = num(input, "alpha")?;
            let a = matrix(&input["A"])?;
            let b = matrix(&input["B"])?;
            let c = matrix(&input["C"])?;
            let dt = num_or(input, "dt", 0.1)?;
            let bx = matvec(&b, &x);
            let h_new = if hist.is_empty() {
                bx.clone()
            } else {
                let offsets: Vec<f64> = (0..hist.len())
                    .map(|k| (hist.len() - k) as f64 * dt)
                    .collect();
                let mut w = decay(&offsets, alpha, 1.0);
                let s: f64 = w.iter().sum::<f64>() + 1e-30;
                for v in w.iter_mut() {
                    *v /= s;
                }
                let dim = bx.len();
                let mut h = vec![0.0; dim];
                for (k, hk) in hist.iter().enumerate() {
                    let cand = matvec(&a, hk);
                    for i in 0..dim {
                        h[i] += w[k] * (cand[i] + bx[i]);
                    }
                }
                h
            };
            Ok(serde_json::json!({"h_new": h_new, "y_new": matvec(&c, &h_new)}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "caputo".to_string(),
        codon: "cp".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Caputo fractional organelle (ALGOS caputo_fractional.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "gamma".to_string(),
                description: "Lanczos Gamma(z)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["z"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "derivative".to_string(),
                description: "Caputo derivative at each t".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["f", "t", "alpha"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "decay".to_string(),
                description: "Power-law decay t^(alpha-1)/Gamma(alpha)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["t", "alpha"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "ssm_step".to_string(),
                description: "Fractional SSM step over history".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["h_history", "x", "alpha", "A", "B", "C"]}),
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
