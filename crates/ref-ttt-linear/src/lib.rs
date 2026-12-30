//! ref-ttt-linear (codon `tl`) — exact port of
//! remote-migrations/diogenes/ALGOS/ttt_linear.py
//! (batch6 lane S). ReadOnly, Proven.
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

fn finite(v: f64, what: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() {
        Ok(if v == 0.0 { 0.0 } else { v })
    } else {
        Err(err(format!("{what} overflowed to non-finite")))
    }
}
fn check_shape(w: &[Vec<f64>], x: &[f64]) -> Result<(), OrganelleError> {
    if w.is_empty() || x.is_empty() {
        return Err(err("W and x must be non-empty"));
    }
    if w.iter().any(|row| row.len() != x.len()) {
        return Err(err("every W row must have exactly x.len() entries"));
    }
    Ok(())
}
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    w.iter()
        .map(|row| finite(row.iter().zip(x).map(|(a, b)| a * b).sum(), "matvec"))
        .collect()
}
fn residual(input: &Value, w: &[Vec<f64>], x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let pred = matvec(w, x)?;
    let target = if input.get("target").is_some() {
        let target = f64_list(&input["target"])?;
        if target.len() != w.len() {
            return Err(err("target must have exactly one entry per W row"));
        }
        target
    } else {
        x.to_vec()
    };
    if target.len() != pred.len() {
        return Err(err("target length must match W rows"));
    }
    pred.iter()
        .zip(&target)
        .map(|(p, t)| finite(p - t, "residual"))
        .collect()
}
fn grad(input: &Value, w: &[Vec<f64>], x: &[f64]) -> Result<Vec<Vec<f64>>, OrganelleError> {
    residual(input, w, x)?
        .iter()
        .map(|r| x.iter().map(|xi| finite(2.0 * r * xi, "grad")).collect())
        .collect()
}
fn step(
    input: &Value,
    w: &[Vec<f64>],
    x: &[f64],
    eta: f64,
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let g = grad(input, w, x)?;
    w.iter()
        .zip(&g)
        .map(|(row, grow)| {
            row.iter()
                .zip(grow)
                .map(|(a, b)| finite(a - eta * b, "step"))
                .collect()
        })
        .collect()
}
fn eta_of(input: &Value) -> Result<f64, OrganelleError> {
    let eta = num_or(input, "eta", 0.01)?;
    if eta < 0.0 {
        return Err(err("eta must be >= 0"));
    }
    Ok(eta)
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {k}")));
        }
    }
    Ok(())
}
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "loss" | "grad" | "step" | "forward" => {
            check_fields(input, &["W", "x", "eta", "target"])?;
            let w = matrix(&input["W"])?;
            let x = f64_list(&input["x"])?;
            cap_len(w.iter().map(|r| r.len()).sum(), "W elements")?;
            cap_len(x.len(), "x")?;
            check_shape(&w, &x)?;
            let eta = eta_of(input)?;
            match op {
                "loss" => Ok(serde_json::json!({"loss": finite(
                    residual(input, &w, &x)?.iter().map(|r| r * r).sum::<f64>(),
                    "loss")?})),
                "grad" => Ok(serde_json::json!({"grad": grad(input, &w, &x)?})),
                "step" => Ok(serde_json::json!({"W": step(input, &w, &x, eta)?})),
                _ => {
                    let w_new = step(input, &w, &x, eta)?;
                    Ok(serde_json::json!({"h": matvec(&w_new, &x)?, "W": w_new}))
                }
            }
        }
        "sequence" => {
            check_fields(input, &["W0", "x_seq", "eta"])?;
            let x_seq = matrix(&input["x_seq"])?;
            let mut w = matrix(&input["W0"])?;
            cap_len(x_seq.len(), "x_seq")?;
            cap_len(w.iter().map(|r| r.len()).sum(), "W0 elements")?;
            if x_seq.is_empty() {
                return Err(err("x_seq must be non-empty"));
            }
            for x in &x_seq {
                check_shape(&w, x)?;
            }
            let eta = eta_of(input)?;
            let mut h_all = Vec::new();
            for x in &x_seq {
                w = step(&serde_json::json!({}), &w, x, eta)?;
                h_all.push(matvec(&w, x)?);
            }
            Ok(serde_json::json!({"H": h_all, "W_final": w}))
        }
        "init" => {
            check_fields(input, &[])?;
            Err(err(
                "numpy default_rng init not ported; supply explicit W/W0",
            ))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ttt-linear".to_string(),
        codon: "tl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference TTT-linear organelle (ALGOS ttt_linear.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "loss".to_string(),
                description: "TTT reconstruction loss".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W", "x"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grad".to_string(),
                description: "TTT gradient".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W", "x"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One TTT weight update".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W", "x"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "Update then project".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W", "x"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sequence".to_string(),
                description: "TTT over a sequence, explicit W0".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x_seq", "W0"]}),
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
