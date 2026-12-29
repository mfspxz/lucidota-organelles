//! ref-rectified-flow (codon `fx`) — exact port of
//! remote-migrations/diogenes/ALGOS/rectified_flow.py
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

fn shape(m: &[Vec<f64>], what: &str) -> Result<(usize, usize), OrganelleError> {
    if m.is_empty() || m[0].is_empty() || m.iter().any(|r| r.len() != m[0].len()) {
        return Err(err(format!(
            "{what} must be a non-empty rectangular matrix"
        )));
    }
    Ok((m.len(), m[0].len()))
}
fn same_shape(a: &[Vec<f64>], b: &[Vec<f64>]) -> Result<(), OrganelleError> {
    if shape(a, "x0")? != shape(b, "x1")? {
        return Err(err("matrices must have identical shape"));
    }
    Ok(())
}
fn velocity(input: &Value, z: &[f64], t: f64) -> Result<Vec<f64>, OrganelleError> {
    // v_fn supplied as affine params: v(z,t) = A z + c*t + d
    let a = matrix(&input["A"])?;
    if shape(&a, "A")? != (z.len(), z.len()) {
        return Err(err("A must be square with dimension matching x0"));
    }
    let mut v = matvec(&a, z);
    for key in ["c", "d"] {
        if input.get(key).is_some() {
            let w = f64_list(&input[key])?;
            if w.len() != z.len() {
                return Err(err(format!("{key} length must match x0")));
            }
            for i in 0..v.len() {
                v[i] += if key == "c" { w[i] * t } else { w[i] };
            }
        }
    }
    Ok(v)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "interpolant" => {
            let x0 = matrix(&input["x0"])?;
            let x1 = matrix(&input["x1"])?;
            same_shape(&x0, &x1)?;
            let t = f64_list(&input["t"])?;
            if t.len() != x0.len() {
                return Err(err("t length must match rows"));
            }
            let out: Vec<Vec<f64>> = x0
                .iter()
                .zip(&x1)
                .zip(&t)
                .map(|((a, b), ti)| {
                    a.iter()
                        .zip(b)
                        .map(|(u, v)| ti * v + (1.0 - ti) * u)
                        .collect()
                })
                .collect();
            Ok(serde_json::json!({"x_t": out}))
        }
        "target" => {
            let x0 = matrix(&input["x0"])?;
            let x1 = matrix(&input["x1"])?;
            same_shape(&x0, &x1)?;
            let out: Vec<Vec<f64>> = x0
                .iter()
                .zip(&x1)
                .map(|(a, b)| a.iter().zip(b).map(|(u, v)| v - u).collect())
                .collect();
            Ok(serde_json::json!({"target": out}))
        }
        "loss" => {
            let vp = matrix(&input["v_pred"])?;
            let x0 = matrix(&input["x0"])?;
            let x1 = matrix(&input["x1"])?;
            same_shape(&x0, &x1)?;
            if shape(&vp, "v_pred")? != shape(&x0, "x0")? {
                return Err(err("v_pred shape must match x0/x1"));
            }
            let (mut s, mut n) = (0.0, 0usize);
            for i in 0..vp.len() {
                for j in 0..vp[i].len() {
                    let diff = vp[i][j] - (x1[i][j] - x0[i][j]);
                    s += diff * diff;
                    n += 1;
                }
            }
            Ok(serde_json::json!({"loss": s / n as f64}))
        }
        "euler" | "midpoint" => {
            let steps = match input.get("steps") {
                None => 10,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (1..=100_000).contains(n))
                    .ok_or_else(|| err("steps must be an integer in 1..=100000"))?,
            };
            let dt = 1.0 / steps as f64;
            let mut z = f64_list(&input["x0"])?;
            if z.is_empty() {
                return Err(err("x0 must not be empty"));
            }
            velocity(input, &z, 0.0)?;
            let mut traj = vec![z.clone()];
            for k in 0..steps {
                let t = k as f64 * dt;
                if op == "euler" {
                    let v = velocity(input, &z, t)?;
                    z = z.iter().zip(&v).map(|(zi, vi)| zi + dt * vi).collect();
                } else {
                    let k1 = velocity(input, &z, t)?;
                    let z2: Vec<f64> = z.iter().zip(&k1).map(|(zi, vi)| zi + dt * vi).collect();
                    let k2 = velocity(input, &z2, t + dt)?;
                    z = z
                        .iter()
                        .zip(&k1)
                        .zip(&k2)
                        .map(|((zi, a), b)| zi + 0.5 * dt * (a + b))
                        .collect();
                }
                traj.push(z.clone());
            }
            Ok(serde_json::json!({"trajectory": traj}))
        }
        "straightness" => {
            let traj = matrix(&input["trajectory"])?;
            shape(&traj, "trajectory")?;
            let arc: f64 = traj
                .windows(2)
                .map(|w| {
                    let d: Vec<f64> = w[1].iter().zip(&w[0]).map(|(a, b)| a - b).collect();
                    norm(&d)
                })
                .sum();
            let chord_d: Vec<f64> = traj[traj.len() - 1]
                .iter()
                .zip(&traj[0])
                .map(|(a, b)| a - b)
                .collect();
            let v = if arc > 1e-12 {
                norm(&chord_d) / arc
            } else {
                1.0
            };
            Ok(serde_json::json!({"straightness": v.clamp(0.0, 1.0)}))
        }
        "sample_t" => Err(err(
            "numpy RNG sample_t not ported; supply explicit t values",
        )),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "rectified-flow".to_string(),
        codon: "fx".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference rectified flow organelle (ALGOS rectified_flow.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "interpolant".to_string(),
                description: "t*x1+(1-t)*x0 rows".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "x1", "t"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "target".to_string(),
                description: "x1-x0".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "x1"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "loss".to_string(),
                description: "Mean squared velocity error".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["v_pred", "x0", "x1"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "euler".to_string(),
                description: "Euler solve, affine v(z,t)=A z + c t + d".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "A"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "midpoint".to_string(),
                description: "Midpoint solve, affine v".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0", "A"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "straightness".to_string(),
                description: "Chord/arc straightness".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["trajectory"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sample_t".to_string(),
                description: "numpy RNG sample (rejected)".to_string(),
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
