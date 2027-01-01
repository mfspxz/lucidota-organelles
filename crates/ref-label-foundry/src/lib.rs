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

/// Wave138: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave138: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave138: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    // Wave138: element index+type distinct; 2^53 exact-integer guard.
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("probs: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64()
                    .is_some_and(|i2| i2.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "probs[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "probs[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave138: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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

/// Wave99: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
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
            let batches_v = field(input, "batches")?;
            let batches = batches_v
                .as_array()
                .ok_or_else(|| err(format!("batches: expected array, got {}", shape(batches_v))))?;
            // Wave99: outer batches array was unbounded iteration even
            // though total records were capped.
            if batches.len() > 100_000 {
                return Err(err("batches capped at 100000"));
            }
            for (bi, batch) in batches.iter().enumerate() {
                let batch = batch.as_array().ok_or_else(|| {
                    err(format!(
                        "batches[{bi}]: expected array, got {}",
                        shape(batch)
                    ))
                })?;
                for (ri, r) in batch.iter().enumerate() {
                    total += 1;
                    if total > 100_000 {
                        return Err(err("records capped at 100000"));
                    }
                    if !r.is_object() {
                        return Err(err(format!(
                            "batches[{bi}][{ri}]: expected object, got {}",
                            shape(r)
                        )));
                    }
                    // Wave138: unknown record fields were silently
                    // dropped (typo dropping); reject like top level.
                    if let Some(k) = r
                        .as_object()
                        .unwrap()
                        .keys()
                        .find(|k| !matches!(k.as_str(), "doc_id" | "label"))
                    {
                        return Err(err(format!("unknown field {}", echo(k))));
                    }
                    let label_v = r.get("label").ok_or_else(|| {
                        err(format!("batches[{bi}][{ri}].label: missing required field"))
                    })?;
                    let label = label_v.as_i64().ok_or_else(|| {
                        err(format!(
                            "batches[{bi}][{ri}].label: expected integer, got {}",
                            shape(label_v)
                        ))
                    })?;
                    // -1 is the weak-supervision abstain; any other
                    // out-of-range label is malformed, not an abstain.
                    if !(-1..=1).contains(&label) {
                        return Err(err("label must be -1, 0, or 1"));
                    }
                    let doc_v = r.get("doc_id").ok_or_else(|| {
                        err(format!(
                            "batches[{bi}][{ri}].doc_id: missing required field"
                        ))
                    })?;
                    let doc = doc_v
                        .as_str()
                        // Padded identities split votes from the unpadded
                        // doc (wave66); wave99 also refuses invisible/
                        // bidi/unbounded lookalikes.
                        .filter(|s| canonical_id(s))
                        .ok_or_else(|| {
                            err(format!(
                                "batches[{bi}][{ri}].doc_id: expected canonical identity string, got {}",
                                shape(doc_v)
                            ))
                        })?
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
            let docs_v = field(input, "docs")?;
            let docs = docs_v
                .as_array()
                .ok_or_else(|| err(format!("docs: expected array, got {}", shape(docs_v))))?;
            let given_v = field(input, "given")?;
            let given = given_v
                .as_array()
                .ok_or_else(|| err(format!("given: expected array, got {}", shape(given_v))))?;
            // Wave99: length/cap checks before converting probs (was
            // unbounded conversion ahead of the cap).
            let probs_v = field(input, "probs")?;
            let probs_arr = probs_v
                .as_array()
                .ok_or_else(|| err(format!("probs: expected array, got {}", shape(probs_v))))?;
            if docs.len() != given.len() || given.len() != probs_arr.len() {
                return Err(err("length mismatch"));
            }
            if docs.len() > 100_000 {
                return Err(err("docs capped at 100000"));
            }
            let probs = f64_list(&input["probs"])?;
            let mut errs: Vec<Value> = Vec::new();
            for (i, (doc, (g, p))) in docs.iter().zip(given.iter().zip(&probs)).enumerate() {
                if !doc.is_object() {
                    return Err(err(format!(
                        "docs[{i}]: expected object, got {}",
                        shape(doc)
                    )));
                }
                let g = g.as_i64().filter(|g| *g == 0 || *g == 1).ok_or_else(|| {
                    err(format!(
                        "given[{i}]: expected integer 0 or 1, got {}",
                        shape(g)
                    ))
                })?;
                if !(0.0..=1.0).contains(p) {
                    return Err(err("probs must be in [0, 1]"));
                }
                // Missing id falls back to the doc index, not the
                // count of errors found so far.
                let id = match doc.get("id") {
                    None => i.to_string(),
                    Some(Value::String(s)) if canonical_id(s) => s.clone(),
                    Some(v) => {
                        return Err(err(format!(
                            "docs[{i}].id: expected canonical identity string, got {}",
                            shape(v)
                        )));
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
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["batches"],"properties":{"batches":{"type":"array","maxItems":100000,"items":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["doc_id","label"],"properties":{"doc_id":{"type":"string","minLength":1,"maxLength":4096},"label":{"type":"integer","minimum":-1,"maximum":1}}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "errors".to_string(),
                description: "Find label errors by model probability".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["docs","given","probs"],"properties":{"docs":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string","minLength":1,"maxLength":4096}}},"maxItems":100000},"given":{"type":"array","items":{"type":"integer","minimum":0,"maximum":1},"maxItems":100000},"probs":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"maxItems":100000},"threshold":{"type":"number","minimum":0,"maximum":1,"default":0.65}}}),
                mutation_class: Some(MutationClass::ReadOnly),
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
