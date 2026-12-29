//! ref-shap (codon `sh`) — exact port of
//! remote-migrations/diogenes/ALGOS/shap_attribution.py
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

fn factorial(n: i64) -> f64 {
    (1..=n).map(|i| i as f64).product()
}
fn kernel_weight(k: i64, f: i64) -> f64 {
    factorial(k) * factorial(f - k - 1) / factorial(f)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "kernel_weight" => Ok(serde_json::json!({"weight": kernel_weight(
            input["subset_size"].as_i64().ok_or_else(|| err("subset_size required"))?,
            input["feature_count"].as_i64().ok_or_else(|| err("feature_count required"))?)})),
        "exact_shapley" => {
            // value_fn supplied as table indexed by coalition bitmask
            let values = f64_list(&input["values"])?;
            let j = input["feature_index"]
                .as_i64()
                .ok_or_else(|| err("feature_index required"))? as usize;
            let f = input["feature_count"]
                .as_i64()
                .ok_or_else(|| err("feature_count required"))? as usize;
            if values.len() != 1usize << f || j >= f {
                return Err(err("values must have 2^feature_count entries"));
            }
            let others: Vec<usize> = (0..f).filter(|&i| i != j).collect();
            let mut total = 0.0;
            // combinations(others, k) order = bitmask order over others
            for mask in 0..(1usize << others.len()) {
                let k = mask.count_ones() as i64;
                let mut s = 0usize;
                for (bit, &feat) in others.iter().enumerate() {
                    if mask >> bit & 1 == 1 {
                        s |= 1 << feat;
                    }
                }
                total += kernel_weight(k, f as i64) * (values[s | (1 << j)] - values[s]);
            }
            Ok(serde_json::json!({"shapley_value": total,
                "feature_index": j, "feature_count": f}))
        }
        "mean_abs" => {
            let names = str_list(&input["feature_names"])?;
            let tensor = &input["tensor"];
            let rows = tensor.as_array().ok_or_else(|| err("tensor required"))?;
            // ndim 2: rows x (features+bias); ndim 3: rows x classes x (..)
            let is3 = rows
                .first()
                .and_then(|r| r.as_array())
                .and_then(|r| r.first())
                .map(|v| v.is_array())
                .unwrap_or(false);
            let mut sums: Vec<f64> = Vec::new();
            let mut count = 0usize;
            let add_row = |row: &[f64], sums: &mut Vec<f64>| {
                if sums.is_empty() {
                    *sums = vec![0.0; row.len().saturating_sub(1)];
                }
                for (i, v) in row[..row.len().saturating_sub(1)].iter().enumerate() {
                    sums[i] += v.abs();
                }
            };
            if is3 {
                for r in rows {
                    for c in r.as_array().unwrap() {
                        add_row(&f64_list(c)?, &mut sums);
                        count += 1;
                    }
                }
            } else {
                for r in rows {
                    add_row(&f64_list(r)?, &mut sums);
                    count += 1;
                }
            }
            if count == 0 {
                return Err(err("unsupported_shap_tensor_shape"));
            }
            let n = names.len().min(sums.len());
            let mut ranked: Vec<Value> = (0..n)
                .map(|i| {
                    serde_json::json!({
                "feature": names[i],
                "mean_abs_shap": sums[i] / count as f64 })
                })
                .collect();
            // Python sorted(reverse=True) is stable
            ranked.sort_by(|a, b| {
                b["mean_abs_shap"]
                    .as_f64()
                    .unwrap()
                    .partial_cmp(&a["mean_abs_shap"].as_f64().unwrap())
                    .unwrap()
            });
            Ok(serde_json::json!({"ranked": ranked}))
        }
        "tree_tensor" => Err(err(
            "xgboost/shap optional dependencies not in organelle; use exact_shapley/mean_abs",
        )),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "shap".to_string(),
        codon: "sh".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference SHAP attribution organelle (ALGOS shap_attribution.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "kernel_weight".to_string(),
                description: "Shapley kernel weight".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["subset_size", "feature_count"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "exact_shapley".to_string(),
                description: "Exact Shapley value from value table".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["values", "feature_index", "feature_count"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "mean_abs".to_string(),
                description: "Mean |SHAP| by feature from tensor".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["tensor", "feature_names"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tree_tensor".to_string(),
                description: "XGBoost TreeSHAP tensor (optional dep, rejected)".to_string(),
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
