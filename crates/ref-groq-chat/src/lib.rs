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

/// Wave137: extended invisible set (variation selectors incl.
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
/// Wave137: name the actual JSON shape; non-object inputs and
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
/// Wave137: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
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
    // Wave137: missing vs null vs mistyped distinct; integers beyond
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
/// Wave137: invisible-only text is blank (trim alone let extended
/// invisibles pass as a non-blank prompt/system).
fn nonblank(s: &str) -> bool {
    s.chars()
        .any(|c| !c.is_whitespace() && !c.is_control() && !is_invisible(c))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Wave100: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
/// Wave100: iterative passthrough size accounting with early cap exit
/// (strings/keys/numbers; structure counted per node).
fn value_size_capped(v: &Value, cap: usize) -> Option<usize> {
    let mut total = 0usize;
    let mut stack: Vec<&Value> = vec![v];
    while let Some(x) = stack.pop() {
        total = total.saturating_add(1);
        match x {
            Value::String(s) => total = total.saturating_add(s.len()),
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => {
                for (k, val) in o {
                    total = total.saturating_add(k.len());
                    stack.push(val);
                }
            }
            _ => {}
        }
        if total > cap {
            return None;
        }
    }
    Some(total)
}
fn messages_of(input: &Value) -> Result<Vec<Value>, OrganelleError> {
    let msgs_v = field(input, "messages")?;
    let msgs = msgs_v
        .as_array()
        .ok_or_else(|| err(format!("messages: expected array, got {}", shape(msgs_v))))?;
    if msgs.is_empty() {
        return Err(err("messages must be non-empty"));
    }
    if msgs.len() > 100_000 {
        return Err(err("messages capped at 100000"));
    }
    let mut total_chars = 0usize;
    let mut total_extra = 0usize;
    for (i, m) in msgs.iter().enumerate() {
        if !m.is_object() {
            return Err(err(format!(
                "messages[{i}]: expected object, got {}",
                shape(m)
            )));
        }
        let role_v = m
            .get("role")
            .ok_or_else(|| err(format!("messages[{i}].role: missing required field")))?;
        let role = role_v.as_str().ok_or_else(|| {
            err(format!(
                "messages[{i}].role: expected string, got {}",
                shape(role_v)
            ))
        })?;
        // Wave100: invisible/bidi/unbounded roles mint lookalikes
        // beside the plain role (padded already refused wave66).
        if !canonical_id(role) {
            return Err(err("message role must be canonical identity"));
        }
        let content_v = m
            .get("content")
            .ok_or_else(|| err(format!("messages[{i}].content: missing required field")))?;
        let content = content_v.as_str().ok_or_else(|| {
            err(format!(
                "messages[{i}].content: expected string, got {}",
                shape(content_v)
            ))
        })?;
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
        // Wave100: extra fields pass through preserved, but their total
        // size was unbounded and cloned whole.
        if let Some(obj) = m.as_object() {
            for (k, v) in obj {
                if k != "role" && k != "content" {
                    let extra = value_size_capped(v, 10_000_000)
                        .ok_or_else(|| err("message extra fields capped at 10000000 bytes"))?;
                    total_extra = total_extra.saturating_add(k.len() + extra);
                    if total_extra > 10_000_000 {
                        return Err(err("message extra fields capped at 10000000 bytes"));
                    }
                }
            }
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
            if !nonblank(&prompt) {
                return Err(err("prompt must be non-blank"));
            }
            if system.chars().count() > 1_000_000 || prompt.chars().count() > 1_000_000 {
                return Err(err("system/prompt capped at 1000000 chars"));
            }
            let mut msgs = Vec::new();
            if nonblank(&system) {
                msgs.push(serde_json::json!({"role":"system","content":system}));
            }
            msgs.push(serde_json::json!({"role":"user","content":prompt}));
            Ok(serde_json::json!({"messages":msgs}))
        }
        "message_receipts" => {
            check_keys(input, &["messages", "log_prompts"])?;
            let log = match input.get("log_prompts") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err(format!("log_prompts must be bool, got {}", shape(v))))?,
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
            if !canonical_id(&model) {
                return Err(err("model must be canonical identity"));
            }
            if model.chars().count() > 1_000 {
                return Err(err("model capped at 1000 chars"));
            }
            Ok(serde_json::json!({"model":model,
   "messages":messages_of(input)?,"base_url":"https://api.groq.com/openai/v1"}))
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
        name: "groq-chat".to_string(),
        codon: "gm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq chat bridge message receipt kernels (A71 port)".to_string(),
        contracts: vec![
            Contract {
                op: "build_messages".to_string(),
                description: "Build system+user messages".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["system","prompt"],"properties":{"system":{"type":"string","maxLength":1000000},"prompt":{"type":"string","maxLength":1000000,"description":"non-blank (invisible-only is blank; handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "message_receipts".to_string(),
                description: "Per-message char count + sha256 receipts".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["messages"],"properties":{"messages":{"type":"array","minItems":1,"description":"canonical role identity, total content at most 10000000 chars and extra-field passthrough at most 10000000 bytes (handler-enforced)","items":{"type":"object","required":["role","content"],"properties":{"role":{"type":"string","minLength":1,"maxLength":4096},"content":{"type":"string","maxLength":1000000}}},"maxItems":100000},"log_prompts":{"type":"boolean","default":false}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat completions payload shape (API caller-applied)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["model","messages"],"properties":{"model":{"type":"string","minLength":1,"maxLength":1000},"messages":{"type":"array","minItems":1,"description":"canonical role identity, total content at most 10000000 chars and extra-field passthrough at most 10000000 bytes (handler-enforced)","items":{"type":"object","required":["role","content"],"properties":{"role":{"type":"string","minLength":1,"maxLength":4096},"content":{"type":"string","maxLength":1000000}}},"maxItems":100000}}}),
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
