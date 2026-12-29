//! ref-evolved-hoeffding-gini (codon `eh`) — exact port of
//! remote-migrations/diogenes/ALGOS/evolved/GAUNTLET_SURVIVORS/gen1_hybrid_hoeffding_tree_gini_coefficient_m13_s6.py
//! (batch8 lane Z). ReadOnly, Proven.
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
        .map(|r| f64_list(r))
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
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn hoeffding_bound(r: f64, delta: f64, n: i64) -> Result<f64, OrganelleError> {
    if r <= 0.0 || !(delta > 0.0 && delta < 1.0) || n <= 0 {
        return Err(err("r > 0, 0 < delta < 1, n > 0 required"));
    }
    Ok(((r * r * (1.0 / delta).ln()) / (2.0 * n as f64)).sqrt())
}
fn should_split(
    best: f64,
    second: f64,
    r: f64,
    delta: f64,
    n: i64,
    tie: f64,
) -> Result<Value, OrganelleError> {
    let eps = hoeffding_bound(r, delta, n)?;
    let gap = best - second;
    let split = gap > eps || eps < tie;
    let reason = if gap > eps {
        "gap_exceeds_bound"
    } else if eps < tie {
        "tie_threshold"
    } else {
        "wait"
    };
    Ok(serde_json::json!({"should_split": split, "epsilon": eps,
        "gain_gap": gap, "reason": reason}))
}
fn impurity(counts: &[f64]) -> f64 {
    let total: f64 = counts.iter().sum();
    if total == 0.0 {
        return 0.0;
    }
    1.0 - counts.iter().map(|c| (c / total).powi(2)).sum::<f64>()
}
fn gain(parent: &[f64], left: &[f64], right: &[f64]) -> f64 {
    let n_parent: f64 = parent.iter().sum();
    if n_parent == 0.0 {
        return 0.0;
    }
    impurity(parent)
        - (left.iter().sum::<f64>() / n_parent) * impurity(left)
        - (right.iter().sum::<f64>() / n_parent) * impurity(right)
}
fn gains(input: &Value) -> Result<Vec<(String, f64)>, OrganelleError> {
    let parent = f64_list(&input["parent"])?;
    let splits = input["splits"]
        .as_object()
        .ok_or_else(|| err("splits required"))?;
    // JSON object iteration sorted-key (Python insertion order adaptation).
    let mut out = Vec::new();
    for (attr, pair) in splits {
        out.push((
            attr.clone(),
            gain(&parent, &f64_list(&pair[0])?, &f64_list(&pair[1])?),
        ));
    }
    Ok(out)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bound" => Ok(serde_json::json!({"epsilon": hoeffding_bound(
            num(input, "r")?, num(input, "delta")?,
            input["n"].as_i64().ok_or_else(|| err("n required"))?)?})),
        "should_split" => should_split(
            num(input, "best_gain")?,
            num(input, "second_best_gain")?,
            num(input, "r")?,
            num(input, "delta")?,
            input["n"].as_i64().ok_or_else(|| err("n required"))?,
            num_or(input, "tie_threshold", 0.05)?,
        ),
        "gini_coefficient" => {
            let mut xs = f64_list(&input["values"])?;
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let sum: f64 = xs.iter().sum();
            if xs.is_empty() || sum == 0.0 {
                return Ok(serde_json::json!({"gini": 0.0}));
            }
            if xs[0] < 0.0 {
                return Err(err("values must be non-negative"));
            }
            let n = xs.len() as f64;
            let g: f64 = xs
                .iter()
                .enumerate()
                .map(|(i, x)| (2.0 * (i + 1) as f64 - n - 1.0) * x)
                .sum::<f64>()
                / (n * sum);
            Ok(serde_json::json!({"gini": g}))
        }
        "impurity" => Ok(serde_json::json!(
            {"impurity": impurity(&f64_list(&input["counts"])?)})),
        "gain" => Ok(serde_json::json!({"gain": gain(
            &f64_list(&input["parent"])?, &f64_list(&input["left"])?,
            &f64_list(&input["right"])?)})),
        "gains" => {
            let obj: serde_json::Map<String, Value> = gains(input)?
                .into_iter()
                .map(|(k, v)| (k, serde_json::json!(v)))
                .collect();
            Ok(serde_json::json!({"gains": Value::Object(obj)}))
        }
        "hybrid" => {
            let parent = f64_list(&input["parent"])?;
            let g = gains(input)?;
            if g.is_empty() {
                return Ok(serde_json::json!({"should_split": false,
                    "epsilon": 0.0, "gain_gap": 0.0,
                    "reason": "no_candidates", "chosen_attr": ""}));
            }
            let mut sorted = g.clone();
            sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let (best_attr, best_gain) = sorted[0].clone();
            let second = if sorted.len() > 1 { sorted[1].1 } else { 0.0 };
            let k = parent.len();
            let max_gain = if k > 0 { 1.0 - 1.0 / k as f64 } else { 1.0 };
            let mut decision = should_split(
                best_gain,
                second,
                max_gain,
                num_or(input, "delta", 1e-7)?,
                input["n_samples"].as_i64().unwrap_or(1),
                num_or(input, "tie_threshold", 0.05)?,
            )?;
            decision["chosen_attr"] =
                serde_json::json!(if decision["should_split"].as_bool().unwrap_or(false) {
                    best_attr
                } else {
                    String::new()
                });
            Ok(decision)
        }
        "score" => {
            let parent = f64_list(&input["parent"])?;
            let k = parent.len();
            let max_gain = if k > 0 { 1.0 - 1.0 / k as f64 } else { 1.0 };
            Ok(serde_json::json!({
                "gain": gain(&parent, &f64_list(&input["left"])?,
                             &f64_list(&input["right"])?),
                "epsilon": hoeffding_bound(max_gain,
                    num_or(input, "delta", 1e-7)?,
                    input["n_samples"].as_i64().unwrap_or(1))?}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "evolved-hoeffding-gini".to_string(), codon: "eh".to_string(),
        version: "1.0.0".to_string(), description: "Reference evolved Hoeffding-Gini organelle (ALGOS evolved gen1 hybrid hoeffding-tree/gini port)".to_string(),
        contracts: vec![Contract { op: "bound".to_string(), description: "Hoeffding bound".to_string(), input_schema: serde_json::json!({"type":"object","required":["r", "delta", "n"]}), mutation_class: None, required_capability: None },
Contract { op: "should_split".to_string(), description: "Hoeffding split test".to_string(), input_schema: serde_json::json!({"type":"object","required":["best_gain", "second_best_gain", "r", "delta", "n"]}), mutation_class: None, required_capability: None },
Contract { op: "gini_coefficient".to_string(), description: "Gini inequality coefficient".to_string(), input_schema: serde_json::json!({"type":"object","required":["values"]}), mutation_class: None, required_capability: None },
Contract { op: "impurity".to_string(), description: "Gini impurity".to_string(), input_schema: serde_json::json!({"type":"object","required":["counts"]}), mutation_class: None, required_capability: None },
Contract { op: "gain".to_string(), description: "Gini gain of split".to_string(), input_schema: serde_json::json!({"type":"object","required":["parent", "left", "right"]}), mutation_class: None, required_capability: None },
Contract { op: "gains".to_string(), description: "Per-attribute Gini gains".to_string(), input_schema: serde_json::json!({"type":"object","required":["parent", "splits"]}), mutation_class: None, required_capability: None },
Contract { op: "hybrid".to_string(), description: "Hybrid split decision".to_string(), input_schema: serde_json::json!({"type":"object","required":["parent", "splits"]}), mutation_class: None, required_capability: None },
Contract { op: "score".to_string(), description: "Gain + epsilon score".to_string(), input_schema: serde_json::json!({"type":"object","required":["parent", "left", "right"]}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
