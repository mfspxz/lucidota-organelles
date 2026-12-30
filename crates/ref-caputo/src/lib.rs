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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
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
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let arr = v.as_array().ok_or_else(|| err("number array required"))?;
    if arr.len() > 100_000 {
        return Err(err("number array exceeds 100000 elements"));
    }
    arr.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers (integers <=2^53) required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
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
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 rows"));
    }
    let mut total = 0usize;
    for r in rows {
        total += r
            .as_array()
            .ok_or_else(|| err("matrix (array of number arrays) required"))?
            .len();
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(f64_list(r)?);
    }
    Ok(out)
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
    for (i, c) in C.iter().enumerate().skip(1) {
        x += c / (z + i as f64);
    }
    let t = z + 7.5;
    // log-domain: t^(z+0.5) overflowed for z>~143 although Gamma(z) is finite to z~171
    x.signum()
        * (0.5 * (2.0 * std::f64::consts::PI).ln() + (z + 0.5) * t.ln() - t + x.abs().ln()).exp()
}
fn decay(t: &[f64], alpha: f64, scale: f64) -> Vec<f64> {
    let g = gamma_lanczos(alpha);
    t.iter()
        .map(|&x| {
            if scale == 0.0 {
                0.0
            } else if x == 0.0 {
                if alpha == 1.0 {
                    scale / g
                } else {
                    0.0
                }
            } else {
                scale.signum()
                    * (scale.abs().ln() + (alpha - 1.0) * x.ln() - g.abs().ln()).exp()
                    * g.signum()
            }
        })
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gamma" => {
            check_fields(input, &["z"])?;
            let z = num(input, "z")?;
            if z == 0.0 || (z < 0.0 && z.fract() == 0.0) {
                return Err(err("gamma pole at non-positive integers"));
            }
            let g = gamma_lanczos(z);
            if !g.is_finite() {
                return Err(err("gamma result non-finite"));
            }
            Ok(serde_json::json!({"gamma": nz(g)}))
        }
        "derivative" => {
            check_fields(input, &["f", "t", "alpha"])?;
            let alpha = num(input, "alpha")?;
            let f = f64_list(&input["f"])?;
            let t = f64_list(&input["t"])?;
            if f.len() as u128 * f.len() as u128 > 10_000_000 {
                return Err(err("derivative work cap exceeded"));
            }
            if f.len() != t.len() || f.is_empty() {
                return Err(err("f and t must match and be non-empty"));
            }
            if !(0.0 < alpha && alpha < 1.0) {
                return Err(err("alpha must be in (0, 1)"));
            }
            if t.windows(2).any(|w| w[1] <= w[0]) {
                return Err(err("t must be strictly increasing"));
            }
            let prefactor = 1.0 / gamma_lanczos(1.0 - alpha);
            let mut result = vec![0.0; f.len()];
            for k in 1..f.len() {
                let mut acc = 0.0;
                for j in 0..k {
                    let dt = t[j + 1] - t[j];
                    let f_prime = f[j + 1] / dt - f[j] / dt;
                    let t_mid = 0.5 * t[j] + 0.5 * t[j + 1];
                    acc += f_prime * ((t[k] - t_mid).powf(-alpha) * dt);
                }
                result[k] = prefactor * acc;
            }
            if result.iter().any(|v| !v.is_finite()) {
                return Err(err("derivative result non-finite"));
            }
            Ok(serde_json::json!({"derivative": result.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "decay" => {
            check_fields(input, &["t", "alpha", "scale"])?;
            let scale = num_or(input, "scale", 1.0)?;
            let alpha = num(input, "alpha")?;
            let t = f64_list(&input["t"])?;
            if t.is_empty() || alpha <= 0.0 || !gamma_lanczos(alpha).is_finite() {
                return Err(err("decay requires non-empty t and finite-gamma alpha > 0"));
            }
            if t.iter().any(|&x| x < 0.0 || (x == 0.0 && alpha < 1.0)) {
                return Err(err("decay t must be >= 0 (and > 0 when alpha < 1)"));
            }
            let out = decay(&t, alpha, scale);
            if out.iter().any(|v| !v.is_finite()) {
                return Err(err("decay result non-finite"));
            }
            Ok(serde_json::json!({"decay": out.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "ssm_step" => {
            check_fields(input, &["h_history", "x", "alpha", "A", "B", "C", "dt"])?;
            let dt = num_or(input, "dt", 0.1)?;
            let alpha = num(input, "alpha")?;
            let hist = matrix(&input["h_history"])?;
            let x = f64_list(&input["x"])?;
            let a = matrix(&input["A"])?;
            let b = matrix(&input["B"])?;
            let c = matrix(&input["C"])?;
            if alpha <= 0.0 || !gamma_lanczos(alpha).is_finite() || dt <= 0.0 {
                return Err(err("ssm_step requires alpha > 0 (finite gamma) and dt > 0"));
            }
            if x.is_empty() || b.is_empty() || b.iter().any(|r| r.len() != x.len()) {
                return Err(err("B rows must match non-empty x"));
            }
            let dim = b.len();
            if a.len() != dim
                || a.iter().any(|r| r.len() != dim)
                || c.is_empty()
                || c.iter().any(|r| r.len() != dim)
                || hist.iter().any(|r| r.len() != dim)
            {
                return Err(err("A/C/h_history shapes must match B dimension"));
            }
            if hist.len() as u128 * (dim as u128) * (dim as u128) > 10_000_000 {
                return Err(err("ssm_step work cap exceeded"));
            }
            let bx = matvec(&b, &x);
            let h_new = if hist.is_empty() {
                bx.clone()
            } else {
                let logw: Vec<f64> = (0..hist.len())
                    .map(|k| {
                        let offset = (hist.len() - k) as f64 * dt;
                        (alpha - 1.0) * offset.ln()
                    })
                    .collect();
                let mx = logw.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let mut w: Vec<f64> = logw.iter().map(|v| (v - mx).exp()).collect();
                let s: f64 = w.iter().sum();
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
            let y_new = matvec(&c, &h_new);
            if h_new.iter().chain(&y_new).any(|v| !v.is_finite()) {
                return Err(err("ssm_step result non-finite"));
            }
            Ok(
                serde_json::json!({"h_new": h_new.iter().map(|v| nz(*v)).collect::<Vec<_>>(), "y_new": y_new.iter().map(|v| nz(*v)).collect::<Vec<_>>()}),
            )
        }
        _ => Err(OrganelleError::not_found("unknown op")),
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["z"],"properties":{"z":{"type":"number"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "derivative".to_string(),
                description: "Caputo derivative at each t".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["f","t","alpha"],"properties":{"f":{"type":"array","maxItems":100000},"t":{"type":"array","maxItems":100000},"alpha":{"type":"number","minimum":0,"maximum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "decay".to_string(),
                description: "Power-law decay t^(alpha-1)/Gamma(alpha)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["t","alpha"],"properties":{"t":{"type":"array","maxItems":100000},"alpha":{"type":"number","minimum":0},"scale":{"type":"number"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "ssm_step".to_string(),
                description: "Fractional SSM step over history".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["h_history","x","alpha","A","B","C"],"properties":{"h_history":{"type":"array"},"x":{"type":"array","maxItems":100000},"alpha":{"type":"number","minimum":0},"A":{"type":"array"},"B":{"type":"array"},"C":{"type":"array"},"dt":{"type":"number","minimum":0}}}),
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
