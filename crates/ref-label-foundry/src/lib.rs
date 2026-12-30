//! ref-label-foundry (codon `lf`) — exact port of
//! remote-migrations/diogenes/ALGOS/label_foundry.py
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {k}")));
    }
    Ok(())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "aggregate" => {
            check_keys(input, &["batches"])?;
            let mut votes: Vec<(String, Vec<i64>)> = Vec::new();
            let mut index: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            let mut total = 0usize;
            for batch in input["batches"]
                .as_array()
                .ok_or_else(|| err("batches array required"))?
            {
                for r in batch
                    .as_array()
                    .ok_or_else(|| err("batch arrays required"))?
                {
                    total += 1;
                    if total > 100_000 {
                        return Err(err("records capped at 100000"));
                    }
                    if !r.is_object() {
                        return Err(err("record objects required"));
                    }
                    let label = r["label"].as_i64().ok_or_else(|| err("label required"))?;
                    // -1 is the weak-supervision abstain; any other
                    // out-of-range label is malformed, not an abstain.
                    if !(-1..=1).contains(&label) {
                        return Err(err("label must be -1, 0, or 1"));
                    }
                    let doc = r["doc_id"]
                        .as_str()
                        // Padded identities split votes from the unpadded
                        // doc (wave66, as bayes-claim); refuse them.
                        .filter(|s| !s.is_empty() && s.trim() == *s)
                        .ok_or_else(|| err("doc_id required (non-empty unpadded string)"))?
                        .to_string();
                    if label == 0 || label == 1 {
                        // Indexed lookup: first-seen order preserved,
                        // no quadratic scan over distinct docs.
                        if let Some(&i) = index.get(&doc) {
                            votes[i].1.push(label);
                        } else {
                            index.insert(doc.clone(), votes.len());
                            votes.push((doc, vec![label]));
                        }
                    }
                }
            }
            Ok(serde_json::json!({"labels": votes.iter().map(|(doc, vs)| {
                let ones = vs.iter().filter(|&&v| v == 1).count();
                let zeros = vs.len() - ones;
                let label = if ones >= zeros { 1 } else { 0 };
                let conf = if label == 1 { ones } else { zeros } as f64 / vs.len() as f64;
                serde_json::json!({"doc_id": doc, "label": label, "confidence": conf})
            }).collect::<Vec<_>>()}))
        }
        "errors" => {
            check_keys(input, &["docs", "given", "probs", "threshold"])?;
            // Optional threshold parsed first (wave66): mistyped value
            // must not be masked by array shape/length errors.
            // Absent default 0.65 preserved.
            let threshold = num_or(input, "threshold", 0.65)?;
            if !(0.0..=1.0).contains(&threshold) {
                return Err(err("threshold must be in [0, 1]"));
            }
            let docs = input["docs"]
                .as_array()
                .ok_or_else(|| err("docs array required"))?;
            let given = input["given"]
                .as_array()
                .ok_or_else(|| err("given array required"))?;
            let probs = f64_list(&input["probs"])?;
            if docs.len() != given.len() || given.len() != probs.len() {
                return Err(err("length mismatch"));
            }
            if docs.len() > 100_000 {
                return Err(err("docs capped at 100000"));
            }
            let mut errs: Vec<Value> = Vec::new();
            for (i, (doc, (g, p))) in docs.iter().zip(given.iter().zip(&probs)).enumerate() {
                if !doc.is_object() {
                    return Err(err("doc objects required"));
                }
                let g = g
                    .as_i64()
                    .filter(|g| *g == 0 || *g == 1)
                    .ok_or_else(|| err("given labels must be 0 or 1"))?;
                if !(0.0..=1.0).contains(p) {
                    return Err(err("probs must be in [0, 1]"));
                }
                // Missing id falls back to the doc index, not the
                // count of errors found so far.
                let id = match doc.get("id") {
                    None => i.to_string(),
                    Some(Value::String(s)) if !s.is_empty() && s.trim() == s.as_str() => s.clone(),
                    Some(_) => {
                        return Err(err("doc id must be a non-empty string"));
                    }
                };
                let errp = if g == 0 { *p } else { 1.0 - p };
                if errp >= threshold {
                    errs.push(serde_json::json!({"doc_id": id, "given_label": g,
                        "suggested_label": 1 - g, "error_probability": errp}));
                }
            }
            errs.sort_by(|a, b| {
                b["error_probability"]
                    .as_f64()
                    .unwrap()
                    .partial_cmp(&a["error_probability"].as_f64().unwrap())
                    .unwrap()
            });
            Ok(serde_json::json!({"errors": errs}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "label-foundry".to_string(),
        codon: "lf".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference label foundry organelle (ALGOS label_foundry.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "aggregate".to_string(),
                description: "Majority-vote weak-supervision aggregation".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["batches"],"properties":{"batches":{"type":"array","items":{"type":"array","items":{"type":"object"}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "errors".to_string(),
                description: "Find label errors by model probability".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["docs","given","probs"],"properties":{"docs":{"type":"array","items":{"type":"object"},"maxItems":100000},"given":{"type":"array","items":{"type":"integer"},"maxItems":100000},"probs":{"type":"array","items":{"type":"number"},"maxItems":100000},"threshold":{"type":"number","minimum":0,"maximum":1}}}),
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
