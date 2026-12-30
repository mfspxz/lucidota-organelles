//! ref-groq-chat (codon `gm`) — port of remote-migrations/diogenes/scripts/groq_chat_cli.py (A71) (batch10 lane AB). ReadOnly, Proven.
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

fn messages_of(input: &Value) -> Result<Vec<Value>, OrganelleError> {
    let msgs = input["messages"]
        .as_array()
        .ok_or_else(|| err("messages required (array)"))?;
    if msgs.is_empty() {
        return Err(err("messages must be non-empty"));
    }
    if msgs.len() > 100_000 {
        return Err(err("messages capped at 100000"));
    }
    let mut total_chars = 0usize;
    for m in msgs {
        let role = m["role"]
            .as_str()
            .ok_or_else(|| err("message role required (string)"))?;
        if role.trim().is_empty() {
            return Err(err("message role must be non-blank"));
        }
        // Padded roles pose as distinct identities (wave66).
        if role.trim() != role {
            return Err(err("message role must be unpadded"));
        }
        let content = m["content"]
            .as_str()
            .ok_or_else(|| err("message content required (string)"))?;
        let n = content.chars().count();
        if n > 1_000_000 {
            return Err(err("message content capped at 1000000 chars"));
        }
        // Total budget (wave66): per-message caps alone allow
        // 100000 x 1000000 chars of hashing/cloning.
        total_chars += n;
        if total_chars > 10_000_000 {
            return Err(err("messages total content capped at 10000000 chars"));
        }
    }
    Ok(msgs.clone())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "build_messages" => {
            check_keys(input, &["system", "prompt"])?;
            // system/prompt are manifest-required; mistyped/missing must
            // not silently become "".
            let system = text_of(input, "system")?;
            let prompt = text_of(input, "prompt")?;
            if prompt.trim().is_empty() {
                return Err(err("prompt must be non-blank"));
            }
            if system.chars().count() > 1_000_000 || prompt.chars().count() > 1_000_000 {
                return Err(err("system/prompt capped at 1000000 chars"));
            }
            let mut msgs = Vec::new();
            if !system.trim().is_empty() {
                msgs.push(serde_json::json!({"role":"system","content":system}));
            }
            msgs.push(serde_json::json!({"role":"user","content":prompt}));
            Ok(serde_json::json!({"messages":msgs}))
        }
        "message_receipts" => {
            check_keys(input, &["messages", "log_prompts"])?;
            let log = match input.get("log_prompts") {
                None => false,
                Some(v) => v.as_bool().ok_or_else(|| err("log_prompts must be bool"))?,
            };
            let rows: Vec<Value> = messages_of(input)?
                .iter()
                .map(|m| {
                    let c = m["content"].as_str().unwrap_or("");
                    let mut r = serde_json::json!({"role":m["role"].as_str().unwrap_or(""),
    "content_chars":c.chars().count(),"content_sha256":sha256_hex(c.as_bytes())});
                    if log {
                        r["content_text"] = Value::String(c.into());
                    }
                    r
                })
                .collect();
            Ok(serde_json::json!({"receipts":rows}))
        }
        "payload" => {
            check_keys(input, &["model", "messages"])?;
            let model = text_of(input, "model")?;
            if model.trim().is_empty() {
                return Err(err("model must be non-blank"));
            }
            if model.trim() != model.as_str() {
                return Err(err("model must be unpadded"));
            }
            if model.chars().count() > 1_000 {
                return Err(err("model capped at 1000 chars"));
            }
            Ok(serde_json::json!({"model":model,
   "messages":messages_of(input)?,"base_url":"https://api.groq.com/openai/v1"}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "groq-chat".to_string(),
        codon: "gm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq chat bridge message receipt kernels (A71 port)".to_string(),
        contracts: vec![
            Contract {
                op: "build_messages".to_string(),
                description: "Build system+user messages".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["system","prompt"],"properties":{"system":{"type":"string","maxLength":1000000},"prompt":{"type":"string","maxLength":1000000}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "message_receipts".to_string(),
                description: "Per-message char count + sha256 receipts".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["messages"],"properties":{"messages":{"type":"array","items":{"type":"object"},"maxItems":100000},"log_prompts":{"type":"boolean"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat completions payload shape (API caller-applied)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["model","messages"],"properties":{"model":{"type":"string","maxLength":1000},"messages":{"type":"array","items":{"type":"object"},"maxItems":100000}}}),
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
