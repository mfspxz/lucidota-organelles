//! ref-bayes (codon `by`) — exact port of
//! remote-migrations/diogenes/ALGOS/bayes_update.py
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

pub fn bayes_marginal(
    prior: f64,
    likelihood: f64,
    false_positive: f64,
) -> Result<f64, OrganelleError> {
    if ![prior, likelihood, false_positive]
        .iter()
        .all(|x| (0.0..=1.0).contains(x))
    {
        return Err(err("probabilities must be in [0,1]"));
    }
    Ok(likelihood * prior + false_positive * (1.0 - prior))
}
pub fn bayes_update(prior: f64, likelihood: f64, marginal: f64) -> Result<f64, OrganelleError> {
    if ![prior, likelihood].iter().all(|x| (0.0..=1.0).contains(x)) {
        return Err(err("probabilities must be in [0,1]"));
    }
    if !(marginal > 0.0 && marginal <= 1.0) {
        return Err(err("P(E) must be in (0,1]"));
    }
    let out = prior * likelihood / marginal;
    if out.is_finite() && out <= 1.0 {
        Ok(out)
    } else {
        Err(err("inconsistent probabilities: posterior > 1"))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "marginal" => Ok(serde_json::json!({"marginal": bayes_marginal(
            num(input, "prior")?, num(input, "likelihood")?,
            num(input, "false_positive")?)?})),
        "update" => Ok(serde_json::json!({"posterior": bayes_update(
            num(input, "prior")?, num(input, "likelihood")?,
            num(input, "marginal")?)?})),
        "posterior" => {
            let (p, l) = (num(input, "prior")?, num(input, "likelihood")?);
            let m = bayes_marginal(p, l, num(input, "false_positive")?)?;
            Ok(serde_json::json!({"posterior": bayes_update(p, l, m)?, "marginal": m}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "bayes".to_string(),
        codon: "by".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Bayesian update organelle (ALGOS bayes_update.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "marginal".to_string(),
                description: "P(E) = likelihood*prior + false_positive*(1-prior)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["prior", "likelihood", "false_positive"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "Posterior = prior*likelihood/marginal".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["prior", "likelihood", "marginal"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "posterior".to_string(),
                description: "Composition: marginal then update in one call".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["prior", "likelihood", "false_positive"]}),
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
