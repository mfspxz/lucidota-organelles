//! ref-infotaxis (codon `it`) — exact port of
//! remote-migrations/diogenes/ALGOS/infotaxis.py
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

pub fn entropy(probs: &[f64], eps: f64) -> Result<f64, OrganelleError> {
    let total: f64 = probs.iter().sum();
    if total <= 0.0 {
        return Err(err("positive probability mass required"));
    }
    Ok(-probs
        .iter()
        .filter(|&&p| p > 0.0)
        .map(|p| (p / total) * (p / total).max(eps).ln())
        .sum::<f64>())
}
fn expected(p_hit: f64, hit: &[f64], miss: &[f64]) -> Result<f64, OrganelleError> {
    if !(0.0..=1.0).contains(&p_hit) {
        return Err(err("p_hit must be in [0,1]"));
    }
    Ok(p_hit * entropy(hit, 1e-12)? + (1.0 - p_hit) * entropy(miss, 1e-12)?)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "entropy" => Ok(serde_json::json!({"entropy": entropy(
            &f64_list(&input["probabilities"])?, num_or(input, "eps", 1e-12)?)?})),
        "expected" => Ok(serde_json::json!({"expected_entropy": expected(
            num(input, "p_hit")?, &f64_list(&input["hit_state"])?,
            &f64_list(&input["miss_state"])?)?})),
        "best_action" => {
            let actions = input["actions"]
                .as_object()
                .ok_or_else(|| err("actions required"))?;
            if actions.is_empty() {
                return Err(err("actions required"));
            }
            let mut best: Option<(f64, String)> = None;
            for (name, spec) in actions {
                let a = spec
                    .as_array()
                    .ok_or_else(|| err("action [p_hit,hit,miss] required"))?;
                if a.len() != 3 {
                    return Err(err("action [p_hit,hit,miss] required"));
                }
                let p = a[0].as_f64().ok_or_else(|| err("p_hit number required"))?;
                let e = expected(p, &f64_list(&a[1])?, &f64_list(&a[2])?)?;
                let cand = (e, name.clone());
                if best.as_ref().map(|b| cand < *b).unwrap_or(true) {
                    best = Some(cand);
                }
            }
            let (e, name) = best.unwrap();
            Ok(serde_json::json!({"action": name, "expected_entropy": e}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "infotaxis".to_string(),
        codon: "it".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference infotaxis organelle (ALGOS infotaxis.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "entropy".to_string(),
                description: "Normalized Shannon entropy (nats)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["probabilities"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "expected".to_string(),
                description: "Expected entropy under hit/miss".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["p_hit", "hit_state", "miss_state"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "best_action".to_string(),
                description: "Action minimizing expected entropy".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["actions"]}),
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
