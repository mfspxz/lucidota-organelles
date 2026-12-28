//! ref-regret (codon `rg`) — exact port of
//! remote-migrations/diogenes/ALGOS/regret_engine.py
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

pub struct Action {
    pub id: String,
    pub value: f64,
}
fn actions(input: &Value) -> Result<Vec<Action>, OrganelleError> {
    input["actions"]
        .as_array()
        .ok_or_else(|| err("actions array required"))?
        .iter()
        .map(|a| {
            Ok(Action {
                id: a["id"]
                    .as_str()
                    .ok_or_else(|| err("action id required"))?
                    .to_string(),
                value: num(a, "expected_value")?
                    - num_or(a, "cost", 0.0)?
                    - num_or(a, "risk", 0.0)?,
            })
        })
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let acts = actions(input)?;
    match op {
        "strategy" => {
            if acts.is_empty() {
                return Ok(serde_json::json!({"weights": {}, "n_actions": 0}));
            }
            let mut cf: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
            if let Some(list) = input["counterfactuals"].as_array() {
                for c in list {
                    let id = c["action_id"]
                        .as_str()
                        .ok_or_else(|| err("counterfactual action_id required"))?;
                    cf.insert(
                        id.to_string(),
                        num(c, "outcome_value")? * num_or(c, "probability", 1.0)?,
                    );
                }
            }
            let vals: Vec<(String, f64)> = acts
                .iter()
                .map(|a| {
                    (
                        a.id.clone(),
                        a.value + cf.get(&a.id).copied().unwrap_or(0.0),
                    )
                })
                .collect();
            let best = vals
                .iter()
                .map(|(_, v)| *v)
                .fold(f64::NEG_INFINITY, f64::max);
            let w: Vec<(String, f64)> = vals
                .iter()
                .map(|(k, v)| (k.clone(), (v - best).exp()))
                .collect();
            let total: f64 = w.iter().map(|(_, v)| v).sum();
            let total = if total == 0.0 { 1.0 } else { total };
            let weights: serde_json::Map<String, Value> = w
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(v / total)))
                .collect();
            Ok(serde_json::json!({"weights": weights, "n_actions": acts.len()}))
        }
        "rank" => {
            let mut ranked: Vec<&Action> = acts.iter().collect();
            ranked.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap().then(a.id.cmp(&b.id)));
            Ok(serde_json::json!({"ranking": ranked.iter()
                .map(|a| serde_json::json!({"id": a.id, "score": a.value}))
                .collect::<Vec<_>>()}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "regret".to_string(),
        codon: "rg".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference regret-weighted strategy organelle (ALGOS regret_engine.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "strategy".to_string(),
                description: "Softmax weights over EV-cost-risk+counterfactual".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["actions"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "rank".to_string(),
                description: "Actions ranked by EV-cost-risk desc, id asc on ties".to_string(),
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
