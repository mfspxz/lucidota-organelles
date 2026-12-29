//! ref-mass-extraction (codon `mx`) — port of remote-migrations/diogenes/scripts/groq_mass_extraction.py (A75) (batch10 lane AB). ReadOnly, Proven.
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
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn extract_json(text: &str) -> Option<Value> {
    let mut cleaned = text.trim().to_string();
    if cleaned.starts_with("```") {
        if let Some(i) = cleaned.find('\n') {
            cleaned = cleaned[i + 1..].to_string();
        }
    }
    if cleaned.trim_end().ends_with("```") {
        let t = cleaned.trim_end();
        cleaned = t[..t.len() - 3].to_string();
    }
    let start = cleaned.find('{')?;
    let cleaned = &cleaned[start..];
    if let Ok(v) = serde_json::from_str::<Value>(cleaned) {
        return Some(v);
    }
    if let Some(last) = cleaned.rfind('}') {
        if last > 0 {
            if let Ok(v) = serde_json::from_str::<Value>(&cleaned[..last + 1]) {
                return Some(v);
            }
        }
    }
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, c) in cleaned.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        if c == '\\' && in_str {
            esc = true;
            continue;
        }
        if c == '"' {
            in_str = !in_str;
            continue;
        }
        if in_str {
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                if let Ok(v) = serde_json::from_str::<Value>(&cleaned[..i + 1]) {
                    return Some(v);
                }
            }
        }
    }
    None
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "extract_json" => Ok(serde_json::json!({"object":extract_json(&text_of(input,"text")?)})),
        "extract_jsonl" => {
            let text = text_of(input, "text")?;
            let mut results = Vec::new();
            for line in text.trim().lines() {
                let l = line.trim();
                if l.starts_with('{') {
                    if let Ok(v) = serde_json::from_str::<Value>(l) {
                        results.push(v);
                    }
                }
            }
            if results.is_empty() {
                if let Some(p) = extract_json(&text) {
                    if let Some(a) = p.as_array() {
                        results = a.clone();
                    } else {
                        let mut found = false;
                        for k in [
                            "extracted_pairs",
                            "labels",
                            "pairs",
                            "records",
                            "items",
                            "data",
                        ] {
                            if let Some(a) = p[k].as_array() {
                                results = a.clone();
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            results = vec![p];
                        }
                    }
                }
            }
            Ok(serde_json::json!({"records":results}))
        }
        "chunk_records" => {
            let recs = input["records"].as_array().cloned().unwrap_or_default();
            let size = (input["chunk_size"].as_u64().unwrap_or(1) as usize).max(1);
            let chunks: Vec<Value> = recs
                .chunks(size)
                .map(|c| Value::Array(c.to_vec()))
                .collect();
            Ok(serde_json::json!({"chunks":chunks}))
        }
        "merge_labels" => {
            let records = input["records"].as_array().cloned().unwrap_or_default();
            let labels = input["labels"].as_array().cloned().unwrap_or_default();
            let mut map = std::collections::HashMap::new();
            for lb in &labels {
                let rid = lb["id"].as_str().unwrap_or("").trim().to_string();
                if !rid.is_empty() {
                    map.insert(rid, lb.clone());
                }
            }
            let now = input["now"].as_str().unwrap_or("");
            let mut pairs = Vec::new();
            for (idx, rec) in records.iter().enumerate() {
                let rid = rec["id"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| rec["id"].to_string());
                let rid = rid.trim().to_string();
                let lb = map
                    .get(&rid)
                    .cloned()
                    .or_else(|| map.get(&format!("r{}", idx + 1)).cloned())
                    .or_else(|| map.get(&idx.to_string()).cloned())
                    .or_else(|| labels.get(idx).cloned())
                    .unwrap_or(Value::Null);
                let mut messages = rec["messages"].as_array().cloned().unwrap_or_default();
                if messages.is_empty() {
                    let text = rec["full_text"]
                        .as_str()
                        .or_else(|| rec["text"].as_str())
                        .or_else(|| rec["full"].as_str())
                        .unwrap_or("");
                    if !text.is_empty() {
                        let issues = rec["sections"]["issues"].as_str().unwrap_or("");
                        let concl = rec["sections"]["conclusion"].as_str().unwrap_or("");
                        messages = vec![
                            serde_json::json!({"role":"user","content":if issues.is_empty(){"Analyze this case"}else{issues}}),
                            serde_json::json!({"role":"assistant","content":if concl.is_empty(){&text[..text.len().min(2000)]}else{concl}}),
                        ];
                    }
                }
                let hash_label = if lb.is_null() {
                    String::new()
                } else {
                    // Python json.dumps(lb,sort_keys=True) default separators.
                    sha256_hex(serde_json::to_string(&lb).unwrap().as_bytes())
                };
                pairs.push(serde_json::json!({"id":rid,"source":input["source_file"],
    "content_type":lb["content_type"].as_str().unwrap_or("unknown"),
    "reasoning_patterns":lb.get("reasoning_patterns").cloned().unwrap_or(serde_json::json!([])),
    "claim_codes":rec.get("claim_codes").cloned().unwrap_or_else(||lb.get("claim_codes").cloned().unwrap_or(serde_json::json!([]))),
    "outcome":rec.get("outcome").cloned().unwrap_or_else(||lb.get("outcome").cloned().unwrap_or(serde_json::json!("UNKNOWN"))),
    "quality_score":lb.get("quality_score").cloned().unwrap_or(serde_json::json!(0.5)),
    "training_pair":{"messages":messages.into_iter().take(4).collect::<Vec<_>>()},
    "_source_sha256":input["source_sha"],"_hash_label":hash_label,
    "created_at":lb["created_at"].as_str().unwrap_or(now),
    "processed_at":now,"verified_at":now}));
            }
            Ok(serde_json::json!({"pairs":pairs}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "mass-extraction".to_string(),
        codon: "mx".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq mass extraction JSON merge kernels (A75 port)".to_string(),
        contracts: vec![
            Contract {
                op: "extract_json".to_string(),
                description: "Extract JSON object from fenced/truncated text".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "extract_jsonl".to_string(),
                description: "Extract JSONL objects or wrapped list".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "chunk_records".to_string(),
                description: "Chunk records".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["records", "chunk_size"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "merge_labels".to_string(),
                description: "Merge labels with source records (timestamps caller-supplied)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["records", "labels", "source_file", "source_sha"]}),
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
