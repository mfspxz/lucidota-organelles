//! ref-xgboost (codon `xg`) — exact port of
//! remote-migrations/diogenes/ALGOS/xgboost_objective.py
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

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sigmoid" => {
            if input["margin"].is_array() {
                Ok(serde_json::json!({"p": f64_list(&input["margin"])?
                    .iter().map(|m| sigmoid(*m)).collect::<Vec<_>>()}))
            } else {
                Ok(serde_json::json!({"p": sigmoid(num(input, "margin")?)}))
            }
        }
        "grad_hess" => {
            let y = f64_list(&input["y_true"])?;
            let m = f64_list(&input["margin"])?;
            if y.len() != m.len() {
                return Err(err("y_true/margin length mismatch"));
            }
            let p: Vec<f64> = m.iter().map(|x| sigmoid(*x)).collect();
            Ok(serde_json::json!({
                "grad": p.iter().zip(&y).map(|(pi, yi)| pi - yi).collect::<Vec<_>>(),
                "hess": p.iter().map(|pi| pi * (1.0 - pi)).collect::<Vec<_>>() }))
        }
        "leaf_weight" => Ok(serde_json::json!({"weight":
            -num(input, "gradient_sum")?
            / (num(input, "hessian_sum")? + num_or(input, "reg_lambda", 1.0)?)})),
        "split_gain" => {
            let (gl, hl) = (num(input, "left_gradient")?, num(input, "left_hessian")?);
            let (gr, hr) = (num(input, "right_gradient")?, num(input, "right_hessian")?);
            let lam = num_or(input, "reg_lambda", 1.0)?;
            let gamma = num_or(input, "gamma", 0.0)?;
            let parent = (gl + gr) * (gl + gr) / (hl + hr + lam);
            let children = gl * gl / (hl + lam) + gr * gr / (hr + lam);
            Ok(serde_json::json!({"gain": 0.5 * (children - parent) - gamma}))
        }
        "config_kwargs" => {
            let num_class = input["num_class"]
                .as_i64()
                .ok_or_else(|| err("num_class required"))?;
            let cfg = &input["config"];
            let s = |k: &str, d: &str| cfg[k].as_str().unwrap_or(d).to_string();
            let objective = if num_class > 2 {
                s("objective", "multi:softprob")
            } else {
                "binary:logistic".into()
            };
            let mut out = serde_json::json!({
                "objective": objective,
                "n_estimators": cfg["n_estimators"].as_i64().unwrap_or(96),
                "learning_rate": cfg["learning_rate"].as_f64().unwrap_or(0.08),
                "max_depth": cfg["max_depth"].as_i64().unwrap_or(5),
                "subsample": cfg["subsample"].as_f64().unwrap_or(0.85),
                "colsample_bytree": cfg["colsample_bytree"].as_f64().unwrap_or(0.85),
                "reg_lambda": cfg["reg_lambda"].as_f64().unwrap_or(1.0),
                "min_child_weight": cfg["min_child_weight"].as_f64().unwrap_or(1.0),
                "random_state": cfg["random_state"].as_i64().unwrap_or(414),
                "n_jobs": cfg["n_jobs"].as_i64().unwrap_or(-1),
                "eval_metric": s("eval_metric", "mlogloss"),
                "tree_method": "hist" });
            if num_class > 2 {
                out["num_class"] = serde_json::json!(num_class);
            }
            Ok(serde_json::json!({"kwargs": out}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "xgboost".to_string(),
        codon: "xg".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference XGBoost objective organelle (ALGOS xgboost_objective.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "sigmoid".to_string(),
                description: "Sigmoid of margin(s)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["margin"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grad_hess".to_string(),
                description: "Binary logistic gradient/hessian".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["y_true", "margin"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "leaf_weight".to_string(),
                description: "Optimal leaf weight".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["gradient_sum", "hessian_sum"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "split_gain".to_string(),
                description: "Split gain".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["left_gradient", "left_hessian", "right_gradient", "right_hessian"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "config_kwargs".to_string(),
                description: "XGBClassifier kwargs from config (composition)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["num_class"]}),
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
