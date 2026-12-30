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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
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
                .ok_or_else(|| err("finite numbers required (integers <=2^53)"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number, integers <=2^53)")))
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
            check_fields(input, &["margin"])?;
            if input["margin"].is_array() {
                Ok(serde_json::json!({"p": f64_list(&input["margin"])?
                    .iter().map(|m| sigmoid(*m)).collect::<Vec<_>>()}))
            } else {
                Ok(serde_json::json!({"p": sigmoid(num(input, "margin")?)}))
            }
        }
        "grad_hess" => {
            check_fields(input, &["y_true", "margin"])?;
            let y = f64_list(&input["y_true"])?;
            let m = f64_list(&input["margin"])?;
            if y.len() != m.len() {
                return Err(err("y_true/margin length mismatch"));
            }
            // Wave14: labels outside [0, 1] are not binary-logistic labels.
            if y.iter().any(|v| !(0.0..=1.0).contains(v)) {
                return Err(err("y_true values must be in [0, 1]"));
            }
            let p: Vec<f64> = m.iter().map(|x| sigmoid(*x)).collect();
            Ok(serde_json::json!({
                "grad": p.iter().zip(&y).map(|(pi, yi)| pi - yi).collect::<Vec<_>>(),
                "hess": p.iter().map(|pi| pi * (1.0 - pi)).collect::<Vec<_>>() }))
        }
        "leaf_weight" => {
            check_fields(input, &["gradient_sum", "hessian_sum", "reg_lambda"])?;
            let lam = num_or(input, "reg_lambda", 1.0)?;
            let g = num(input, "gradient_sum")?;
            let h = num(input, "hessian_sum")?;
            // Wave14: h+lam <= 0 used to emit inf (JSON null) or a
            // sign-flipped weight.
            if h < 0.0 || lam < 0.0 || h + lam <= 0.0 {
                return Err(err(
                    "hessian_sum and reg_lambda must be >= 0 with positive sum",
                ));
            }
            // scaled: h+lam can overflow although -g/(h+lam) is finite
            let scale = h.max(lam);
            let weight = -(g / scale) / (h / scale + lam / scale);
            if !weight.is_finite() {
                return Err(err("leaf weight not finite"));
            }
            Ok(serde_json::json!({"weight": nz(weight)}))
        }
        "split_gain" => {
            check_fields(
                input,
                &[
                    "left_gradient",
                    "left_hessian",
                    "right_gradient",
                    "right_hessian",
                    "reg_lambda",
                    "gamma",
                ],
            )?;
            let lam = num_or(input, "reg_lambda", 1.0)?;
            let gamma = num_or(input, "gamma", 0.0)?;
            let (gl, hl) = (num(input, "left_gradient")?, num(input, "left_hessian")?);
            let (gr, hr) = (num(input, "right_gradient")?, num(input, "right_hessian")?);
            // Wave14: negative hessians/lambda/gamma and zero denominators
            // used to emit inf/NaN (JSON null) or nonsense gains.
            if hl < 0.0
                || hr < 0.0
                || lam < 0.0
                || gamma < 0.0
                || hl + lam <= 0.0
                || hr + lam <= 0.0
            {
                return Err(err(
                    "hessians, reg_lambda, gamma must be >= 0 with positive denominators",
                ));
            }
            // Scaled by max |gradient|: gain is homogeneous of degree 1
            // when gradients, hessians and lambda all scale together, so
            // gl*gl overflow no longer rejects a finite true gain.
            let m = gl.abs().max(gr.abs());
            let gain = if m == 0.0 {
                -gamma
            } else {
                let (gl, gr, hl, hr, lam) = (gl / m, gr / m, hl / m, hr / m, lam / m);
                let parent = (gl + gr) * (gl + gr) / (hl + hr + lam);
                let children = gl * gl / (hl + lam) + gr * gr / (hr + lam);
                m * 0.5 * (children - parent) - gamma
            };
            if !gain.is_finite() {
                return Err(err("split gain not finite"));
            }
            Ok(serde_json::json!({"gain": nz(gain)}))
        }
        "config_kwargs" => {
            check_fields(input, &["num_class", "config"])?;
            // optional config shape validated before required num_class
            if let Some(cfg) = input.get("config") {
                if !cfg.is_object() {
                    return Err(err("config must be an object"));
                }
            }
            let num_class = input["num_class"]
                .as_i64()
                .ok_or_else(|| err("num_class required"))?;
            // Wave14: num_class 0/1/negative silently became binary, a
            // non-object config and malformed fields silently defaulted,
            // and an explicit non-binary objective was silently overridden.
            if !(2..=100_000).contains(&num_class) {
                return Err(err("num_class must be >= 2"));
            }
            let cfg = match input.get("config") {
                None => &Value::Null,
                Some(v) if v.is_object() => v,
                Some(_) => return Err(err("config must be an object")),
            };
            if cfg.is_object() {
                check_fields(
                    cfg,
                    &[
                        "objective",
                        "n_estimators",
                        "learning_rate",
                        "max_depth",
                        "subsample",
                        "colsample_bytree",
                        "reg_lambda",
                        "min_child_weight",
                        "random_state",
                        "n_jobs",
                        "eval_metric",
                        "tree_method",
                    ],
                )?;
            }
            let get_i = |k: &str, d: i64| -> Result<i64, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d),
                    Some(v) => v
                        .as_i64()
                        .ok_or_else(|| err(format!("config.{k} must be an integer"))),
                }
            };
            let get_f = |k: &str, d: f64| -> Result<f64, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d),
                    Some(v) => exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                            "config.{k} must be a finite number (integers <=2^53)"
                        ))
                    }),
                }
            };
            let get_s = |k: &str, d: &str| -> Result<String, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d.to_string()),
                    Some(v) => v
                        .as_str()
                        .filter(|s| {
                            !s.is_empty()
                                && s.trim() == *s
                                && s.chars().count() <= 4096
                                && !s.chars().any(|c| c.is_control())
                        })
                        .map(String::from)
                        .ok_or_else(|| {
                            err(format!(
                                "config.{k} must be a non-empty unpadded string <=4096 chars, no control characters"
                            ))
                        }),
                }
            };
            let objective = if num_class > 2 {
                get_s("objective", "multi:softprob")?
            } else {
                let o = get_s("objective", "binary:logistic")?;
                if o != "binary:logistic" {
                    return Err(err("binary objective must be binary:logistic"));
                }
                o
            };
            let n_estimators = get_i("n_estimators", 96)?;
            let learning_rate = get_f("learning_rate", 0.08)?;
            let max_depth = get_i("max_depth", 5)?;
            let subsample = get_f("subsample", 0.85)?;
            let colsample = get_f("colsample_bytree", 0.85)?;
            let reg_lambda = get_f("reg_lambda", 1.0)?;
            let min_child = get_f("min_child_weight", 1.0)?;
            let random_state = get_i("random_state", 414)?;
            let n_jobs = get_i("n_jobs", -1)?;
            if n_estimators <= 0
                || n_estimators > 1_000_000
                || learning_rate <= 0.0
                || learning_rate > 1.0
                || !(0..=1000).contains(&max_depth)
                || random_state > i32::MAX as i64
                || n_jobs > 100_000
                || !(0.0 < subsample && subsample <= 1.0)
                || !(0.0 < colsample && colsample <= 1.0)
                || reg_lambda < 0.0
                || min_child < 0.0
                || random_state < 0
                || n_jobs == 0
                || n_jobs < -1
            {
                return Err(err("config values out of range"));
            }
            let mut out = serde_json::json!({
                "objective": objective,
                "n_estimators": n_estimators,
                "learning_rate": learning_rate,
                "max_depth": max_depth,
                "subsample": subsample,
                "colsample_bytree": colsample,
                "reg_lambda": reg_lambda,
                "min_child_weight": min_child,
                "random_state": random_state,
                "n_jobs": n_jobs,
                "eval_metric": get_s("eval_metric", "mlogloss")?,
                "tree_method": get_s("tree_method", "hist")? });
            if num_class > 2 {
                out["num_class"] = serde_json::json!(num_class);
            }
            Ok(serde_json::json!({"kwargs": out}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["margin"],"properties":{"margin":{}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grad_hess".to_string(),
                description: "Binary logistic gradient/hessian".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["y_true","margin"],"properties":{"y_true":{"type":"array","maxItems":100000,"items":{"type":"number","minimum":0,"maximum":1}},"margin":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "leaf_weight".to_string(),
                description: "Optimal leaf weight".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["gradient_sum","hessian_sum"],"properties":{"gradient_sum":{"type":"number"},"hessian_sum":{"type":"number","minimum":0},"reg_lambda":{"type":"number","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "split_gain".to_string(),
                description: "Split gain".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["left_gradient","left_hessian","right_gradient","right_hessian"],"properties":{"left_gradient":{"type":"number"},"left_hessian":{"type":"number","minimum":0},"right_gradient":{"type":"number"},"right_hessian":{"type":"number","minimum":0},"reg_lambda":{"type":"number","minimum":0},"gamma":{"type":"number","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "config_kwargs".to_string(),
                description: "XGBClassifier kwargs from config (composition)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["num_class"],"properties":{"num_class":{"type":"integer","minimum":2,"maximum":100000},"config":{"type":"object"}}}),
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
