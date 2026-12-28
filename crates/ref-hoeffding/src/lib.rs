//! ref-hoeffding (codon `ho`) — exact port of ALGOS/hoeffding_tree.py (bound + should_split) and hoeffding_gini_split.py:60-227 (gini coefficient/impurity/gain, hybrid split, StreamingNode evaluate; numpy impurity = plain sum of squares). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

type FeatureStats = (
    std::collections::HashMap<i64, usize>,
    std::collections::HashMap<i64, usize>,
);
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

#[allow(dead_code)] // template helper retained for parity/future ops
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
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

pub fn hoeffding_bound(r: f64, delta: f64, n: usize) -> Result<f64, OrganelleError> {
    if r <= 0.0 || !(0.0 < delta && delta < 1.0) || n == 0 {
        return Err(err("r > 0, 0 < delta < 1, n > 0 required"));
    }
    Ok(((r * r * (1.0 / delta).ln()) / (2.0 * n as f64)).sqrt())
}
#[derive(Debug, Clone, Serialize)]
pub struct SplitDecision {
    pub should_split: bool,
    pub epsilon: f64,
    pub gain_gap: f64,
    pub reason: String,
}
pub fn should_split(
    best_gain: f64,
    second_best_gain: f64,
    r: f64,
    delta: f64,
    n: usize,
    tie_threshold: f64,
) -> Result<SplitDecision, OrganelleError> {
    let eps = hoeffding_bound(r, delta, n)?;
    let gap = best_gain - second_best_gain;
    let split = gap > eps || eps < tie_threshold;
    let reason = if gap > eps {
        "gap_exceeds_bound"
    } else if eps < tie_threshold {
        "tie_threshold"
    } else {
        "wait"
    };
    Ok(SplitDecision {
        should_split: split,
        epsilon: eps,
        gain_gap: gap,
        reason: reason.into(),
    })
}
pub fn gini_coefficient(values: &[f64]) -> Result<f64, OrganelleError> {
    let mut xs: Vec<f64> = values.to_vec();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let total: f64 = xs.iter().sum();
    if xs.is_empty() || total == 0.0 {
        return Ok(0.0);
    }
    if xs[0] < 0.0 {
        return Err(err("values must be non-negative"));
    }
    let n = xs.len() as f64;
    Ok(xs
        .iter()
        .enumerate()
        .map(|(i, x)| (2.0 * (i + 1) as f64 - n - 1.0) * x)
        .sum::<f64>()
        / (n * total))
}
fn counts(labels: &[i64]) -> std::collections::HashMap<i64, usize> {
    let mut c = std::collections::HashMap::new();
    for &l in labels {
        *c.entry(l).or_insert(0) += 1;
    }
    c
}
fn impurity_from_counts(c: &std::collections::HashMap<i64, usize>, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    1.0 - c
        .values()
        .map(|&v| {
            let p = v as f64 / total as f64;
            p * p
        })
        .sum::<f64>()
}
pub fn gini_impurity(labels: &[i64]) -> f64 {
    impurity_from_counts(&counts(labels), labels.len())
}
pub fn gini_gain(parent: &[i64], left: &[i64], right: &[i64]) -> f64 {
    let (pc, lc, rc) = (counts(parent), counts(left), counts(right));
    let (np, nl, nr) = (parent.len(), left.len(), right.len());
    if np == 0 {
        return 0.0;
    }
    impurity_from_counts(&pc, np)
        - ((nl as f64 / np as f64) * impurity_from_counts(&lc, nl)
            + (nr as f64 / np as f64) * impurity_from_counts(&rc, nr))
}
pub fn should_split_hybrid(
    gains: &[f64],
    delta: f64,
    n: usize,
    tie_threshold: f64,
) -> Result<SplitDecision, OrganelleError> {
    if gains.is_empty() {
        return Ok(SplitDecision {
            should_split: false,
            epsilon: 0.0,
            gain_gap: 0.0,
            reason: "no_candidates".into(),
        });
    }
    let mut sorted = gains.to_vec();
    sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let best = sorted[0];
    let second = if sorted.len() > 1 { sorted[1] } else { 0.0 };
    should_split(best, second, 0.5, delta, n, tie_threshold)
}
fn labels(v: &Value) -> Result<Vec<i64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("label array required"))?
        .iter()
        .map(|x| x.as_i64().ok_or_else(|| err("label ints required")))
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let delta = input["delta"].as_f64().unwrap_or(1e-7);
    let tie = input["tie_threshold"].as_f64().unwrap_or(0.05);
    match op {
        "bound" => {
            let r = input["r"].as_f64().ok_or_else(|| err("r required"))?;
            let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
            Ok(
                serde_json::json!({"epsilon": hoeffding_bound(r, delta, n)?, "r": r, "delta": delta, "n": n}),
            )
        }
        "should_split" => {
            let best = input["best_gain"]
                .as_f64()
                .ok_or_else(|| err("best_gain required"))?;
            let second = input["second_best_gain"].as_f64().unwrap_or(0.0);
            let r = input["r"].as_f64().unwrap_or(0.5);
            let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
            Ok(serde_json::to_value(should_split(best, second, r, delta, n, tie)?).unwrap())
        }
        "gini_coefficient" => Ok(serde_json::json!({
            "gini_coefficient": gini_coefficient(&f64_list(&input["values"])?)?})),
        "gini_impurity" => Ok(serde_json::json!({
            "gini_impurity": gini_impurity(&labels(&input["labels"])?)})),
        "gini_gain" => Ok(serde_json::json!({"gini_gain": gini_gain(
            &labels(&input["parent"])?, &labels(&input["left"])?, &labels(&input["right"])?)})),
        "hybrid" => {
            let gains = f64_list(&input["gains"])?;
            let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
            Ok(serde_json::to_value(should_split_hybrid(&gains, delta, n, tie)?).unwrap())
        }
        "streaming" => {
            // StreamingNode port: examples folded in order, then evaluate_splits.
            let examples = input["examples"]
                .as_array()
                .ok_or_else(|| err("examples required"))?;
            let mut class_counts: std::collections::HashMap<i64, usize> =
                std::collections::HashMap::new();
            let mut feature_stats: std::collections::HashMap<String, FeatureStats> =
                std::collections::HashMap::new();
            for ex in examples {
                let label = ex["label"].as_i64().ok_or_else(|| err("label required"))?;
                *class_counts.entry(label).or_insert(0) += 1;
                if let Some(feats) = ex["features"].as_object() {
                    for (fid, val) in feats {
                        let entry = feature_stats.entry(fid.clone()).or_default();
                        if val.as_i64().unwrap_or(0) == 0 {
                            *entry.0.entry(label).or_insert(0) += 1;
                        } else {
                            *entry.1.entry(label).or_insert(0) += 1;
                        }
                    }
                }
            }
            let n = examples.len();
            if n < 2 {
                return Ok(serde_json::json!({"should_split": false, "epsilon": 0.0,
                    "gain_gap": 0.0, "reason": "insufficient_examples", "n_examples": n}));
            }
            let parent: Vec<i64> = class_counts
                .iter()
                .flat_map(|(&l, &c)| std::iter::repeat_n(l, c))
                .collect();
            let mut gains: Vec<(String, f64)> = feature_stats
                .iter()
                .map(|(fid, (l, r))| {
                    let left: Vec<i64> = l
                        .iter()
                        .flat_map(|(&x, &c)| std::iter::repeat_n(x, c))
                        .collect();
                    let right: Vec<i64> = r
                        .iter()
                        .flat_map(|(&x, &c)| std::iter::repeat_n(x, c))
                        .collect();
                    (fid.clone(), gini_gain(&parent, &left, &right))
                })
                .collect();
            gains.sort_by(|a, b| a.0.cmp(&b.0));
            let gain_vals: Vec<f64> = gains.iter().map(|g| g.1).collect();
            let decision = should_split_hybrid(&gain_vals, delta, n, tie)?;
            let mut v = serde_json::to_value(&decision).unwrap();
            v["n_examples"] = serde_json::json!(n);
            v["gains"] = serde_json::json!(gains
                .iter()
                .map(|(f, g)| serde_json::json!({"feature": f, "gain": g}))
                .collect::<Vec<_>>());
            Ok(v)
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "hoeffding".to_string(),
        codon: "ho".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Hoeffding bound / Gini split organelle (ALGOS hoeffding port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "bound".to_string(),
                description: "Hoeffding epsilon for range r, delta, n".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["r","n"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "should_split".to_string(),
                description: "Split decision from best/second gain; r/delta/tie optional"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["best_gain","n"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "gini_coefficient".to_string(),
                description: "Gini inequality coefficient of non-negative values".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["values"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "gini_impurity".to_string(),
                description: "Gini impurity of label distribution".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["labels"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "gini_gain".to_string(),
                description: "Gini impurity reduction of a split".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["parent","left","right"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hybrid".to_string(),
                description: "Hoeffding-Gini hybrid split over candidate gains (r=0.5)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["gains","n"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "streaming".to_string(),
                description: "StreamingNode: fold examples, evaluate binary-feature splits"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["examples"]}),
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
