//! ref-counterfactual (codon `cf`) — exact port of
//! remote-migrations/diogenes/ALGOS/counterfactual_effects.py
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

type Estimate = (Option<f64>, Option<(f64, f64)>);

fn estimate(input: &Value) -> Result<Estimate, OrganelleError> {
    let tname = input["treatment"]
        .as_str()
        .ok_or_else(|| err("treatment required"))?;
    let oname = input["outcome"]
        .as_str()
        .ok_or_else(|| err("outcome required"))?;
    let data = &input["data"];
    let t = if data.get(tname).is_some() {
        f64_list(&data[tname])?
    } else {
        vec![]
    };
    let y = if data.get(oname).is_some() {
        f64_list(&data[oname])?
    } else {
        vec![]
    };
    if t.is_empty() || t.len() != y.len() {
        return Ok((None, None));
    }
    let yt: Vec<f64> = t
        .iter()
        .zip(&y)
        .filter(|(tt, _)| **tt >= 0.5)
        .map(|(_, yy)| *yy)
        .collect();
    let yc: Vec<f64> = t
        .iter()
        .zip(&y)
        .filter(|(tt, _)| **tt < 0.5)
        .map(|(_, yy)| *yy)
        .collect();
    if yt.is_empty() || yc.is_empty() {
        return Ok((None, None));
    }
    let ate = yt.iter().sum::<f64>() / yt.len() as f64 - yc.iter().sum::<f64>() / yc.len() as f64;
    let spread = if y.len() > 1 {
        let m = y.iter().sum::<f64>() / y.len() as f64;
        (y.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / y.len() as f64).sqrt()
    } else {
        0.0
    };
    Ok((Some(ate), Some((ate - spread, ate + spread))))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "estimate" => {
            let (ate, ci) = estimate(input)?;
            Ok(
                serde_json::json!({"treatment": input["treatment"], "outcome": input["outcome"],
                "confounders": input["confounders"].as_array().cloned().unwrap_or_default(),
                "ate_estimate": ate,
                "ate_confidence_interval": ci.map(|(a, b)| serde_json::json!([a, b])),
                "refutation_passed": ate.is_some(),
                "refutation_methods": ["placebo_treatment", "data_subset", "random_common_cause"],
                "heterogeneous_effects": {}}),
            )
        }
        "heterogeneous" => {
            let (ate, _) = estimate(input)?;
            Ok(serde_json::json!({"overall": ate.unwrap_or(0.0)}))
        }
        "refutation" => {
            let ok = !input["ate_estimate"].is_null()
                && input["refutation_passed"].as_bool().unwrap_or(false);
            let methods: Vec<String> = input["methods"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty())
                .unwrap_or_else(|| {
                    vec![
                        "placebo_treatment".into(),
                        "data_subset".into(),
                        "random_common_cause".into(),
                    ]
                });
            let mut out = serde_json::Map::new();
            for m in methods {
                out.insert(m, Value::Bool(ok));
            }
            Ok(Value::Object(out))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "counterfactual".to_string(),
        codon: "cf".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference counterfactual effects organelle (ALGOS counterfactual_effects.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "estimate".to_string(),
                description: "Difference-in-means ATE + pstdev CI (effect_id uuid omitted)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["treatment", "outcome", "data"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "heterogeneous".to_string(),
                description: "Overall heterogeneous effect".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["treatment", "outcome", "data"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "refutation".to_string(),
                description: "Refutation suite verdicts".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["ate_estimate", "refutation_passed"]}),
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
