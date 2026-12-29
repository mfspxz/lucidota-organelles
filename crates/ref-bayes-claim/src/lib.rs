//! ref-bayes-claim (codon `bc`) — exact port of
//! remote-migrations/diogenes/ALGOS/bayes_claim_kernel.py
//! (batch5 lane R). ReadOnly, Proven.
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

pub fn update_hypothesis(posterior_in: f64, lr: f64) -> Result<f64, OrganelleError> {
    if lr < 0.0 {
        return Err(err("likelihood_ratio must be non-negative"));
    }
    let p = posterior_in.clamp(0.0, 1.0);
    let posterior = if p <= 0.0 || lr == 0.0 {
        0.0
    } else if p >= 1.0 {
        1.0
    } else {
        let o = p / (1.0 - p) * lr;
        o / (1.0 + o)
    };
    Ok(posterior.clamp(0.0, 1.0))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "update" => {
            let id = input["id"].as_str().ok_or_else(|| err("id required"))?;
            let post = num(input, "posterior")?;
            let ev = input["evidence_id"]
                .as_str()
                .ok_or_else(|| err("evidence_id required"))?;
            let lr = num(input, "likelihood_ratio")?;
            let mut ids: Vec<Value> = input["evidence_ids"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            ids.push(Value::String(ev.to_string()));
            Ok(serde_json::json!({"id": id, "prior": post,
                "posterior": update_hypothesis(post, lr)?, "evidence_ids": ids}))
        }
        "llr" => Err(err(
            "claim-specific likelihood models must be supplied by caller",
        )),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "bayes-claim".to_string(),
        codon: "bc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Bayes claim kernel organelle (ALGOS bayes_claim_kernel.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "update".to_string(),
                description: "Odds-form posterior update appending evidence id".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["id", "posterior", "evidence_id", "likelihood_ratio"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "llr".to_string(),
                description: "Claim-specific LLR: NotImplemented in source, always rejected"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["claim_id"]}),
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
