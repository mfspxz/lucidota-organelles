//! ref-nlms (codon `nl`) — exact port of
//! remote-migrations/diogenes/ALGOS/nlms.py
//! (batch4 lane Q). ReadOnly, Proven.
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

pub fn predict(weights: &[f64], x: &[f64]) -> f64 {
    weights.iter().zip(x).map(|(w, xi)| w * xi).sum()
}
fn checked_predict(weights: &[f64], x: &[f64]) -> Result<f64, OrganelleError> {
    if weights.is_empty() || weights.len() != x.len() {
        return Err(err("weights and input must have equal non-zero length"));
    }
    let p = predict(weights, x);
    if !p.is_finite() {
        return Err(err("prediction is not finite"));
    }
    Ok(p)
}
pub fn update(
    weights: &[f64],
    x: &[f64],
    target: f64,
    mu: f64,
    eps: f64,
) -> Result<(Vec<f64>, f64), OrganelleError> {
    if weights.is_empty() || weights.len() != x.len() {
        return Err(err("weights and input must have equal non-zero length"));
    }
    if !(0.0 < mu && mu < 2.0) {
        return Err(err("mu must be in the interval (0, 2)"));
    }
    if eps <= 0.0 || !eps.is_finite() {
        return Err(err("eps must be positive"));
    }
    if !target.is_finite() {
        return Err(err("target must be finite"));
    }
    let error = target - checked_predict(weights, x)?;
    let power: f64 = x.iter().map(|xi| xi * xi).sum::<f64>() + eps;
    if !power.is_finite() || power <= 0.0 {
        return Err(err("input power is not finite"));
    }
    let next: Vec<f64> = weights
        .iter()
        .zip(x)
        .map(|(w, xi)| w + mu * error * xi / power)
        .collect();
    if !error.is_finite() || next.iter().any(|w| !w.is_finite()) {
        return Err(err("update result is not finite"));
    }
    Ok((next, error))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let weights = f64_list(&input["weights"])?;
    let mu = num_or(input, "mu", 0.5)?;
    let eps = num_or(input, "eps", 1e-9)?;
    match op {
        "predict" => Ok(serde_json::json!({"prediction":
            checked_predict(&weights, &f64_list(&input["x"])?)?})),
        "update" => {
            let (w, e) = update(
                &weights,
                &f64_list(&input["x"])?,
                num(input, "target")?,
                mu,
                eps,
            )?;
            Ok(serde_json::json!({"weights": w, "error": e}))
        }
        "train" => {
            let samples = input["samples"]
                .as_array()
                .ok_or_else(|| err("samples array required"))?;
            let mut w = weights;
            let mut errors = Vec::new();
            for s in samples {
                let pair = s
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| err("sample must be [x, target]"))?;
                let target = pair[1]
                    .as_f64()
                    .filter(|f| f.is_finite())
                    .ok_or_else(|| err("sample target must be a finite number"))?;
                let (nw, e) = update(&w, &f64_list(&pair[0])?, target, mu, eps)?;
                w = nw;
                errors.push(e);
            }
            Ok(serde_json::json!({"weights": w, "errors": errors,
                "n_samples": samples.len()}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "nlms".to_string(),
        codon: "nl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference NLMS adaptive filter organelle (ALGOS nlms.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "predict".to_string(),
                description: "Dot product weights . x (equal non-zero lengths required)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights", "x"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "One NLMS update; returns next weights and error".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights", "x", "target"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "train".to_string(),
                description: "Iterated update over samples [[x, target], ...]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["weights", "samples"]}),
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
