//! ref-groq-tool (codon `gt`) — port of remote-migrations/diogenes/scripts/groq_tool.py (A77)
//! (batch9 lane AA). ReadOnly, Proven.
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

/// Wave144: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave144: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
    field(input, key)?
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| {
            err(format!(
                "{key} must be a finite number, got {}",
                shape(&input[key])
            ))
        })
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
    field(input, key)?
        .as_str()
        .map(String::from)
        .ok_or_else(|| {
            err(format!(
                "{key} must be a string, got {}",
                shape(&input[key])
            ))
        })
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 chars")));
    }
    Ok(())
}
fn padded(s: &str) -> bool {
    s.trim() != s
}
fn identity(s: &str, what: &str) -> Result<(), OrganelleError> {
    // Canonical identity (Wave108): bidi/invisible lookalikes passed as
    // model identities and were echoed into errors/payloads.
    if s.chars().count() > 4096 || s.chars().any(|c| c.is_control() || is_invisible(c)) {
        return Err(err(format!(
            "{what} must be <=4096 chars, no control/invisible/bidi characters"
        )));
    }
    Ok(())
}

const ROUTE_CHAINS: [(&str, &[&str]); 6] = [
    (
        "scout",
        &[
            "qwen/qwen3-32b",
            "openai/gpt-oss-120b",
            "llama-3.3-70b-versatile",
        ],
    ),
    (
        "json",
        &[
            "qwen/qwen3-32b",
            "openai/gpt-oss-120b",
            "llama-3.3-70b-versatile",
        ],
    ),
    (
        "code",
        &[
            "qwen/qwen3-32b",
            "openai/gpt-oss-120b",
            "llama-3.3-70b-versatile",
        ],
    ),
    (
        "reason",
        &[
            "openai/gpt-oss-120b",
            "qwen/qwen3-32b",
            "llama-3.3-70b-versatile",
        ],
    ),
    (
        "critic",
        &[
            "openai/gpt-oss-120b",
            "qwen/qwen3-32b",
            "llama-3.3-70b-versatile",
        ],
    ),
    ("fallback", &["llama-3.3-70b-versatile"]),
];
const SYSTEM_PROMPTS: [(&str, &str); 6] = [
    (
        "scout",
        "You are a fast scout. Return terse, structured findings. Be direct.",
    ),
    (
        "json",
        "You return valid JSON only. No prose. No markdown fences.",
    ),
    (
        "code",
        "You are a senior systems engineer. Return working code with brief explanation.",
    ),
    (
        "reason",
        "You are a deep reasoning judge. Think step by step. Be adversarial.",
    ),
    (
        "critic",
        "You are an adversarial critic. Find flaws, edge cases, and hidden assumptions.",
    ),
    (
        "fallback",
        "You are a helpful assistant. Return clear, concise answers.",
    ),
];
const PREVIEW: [&str; 1] = ["qwen/qwen3-32b"];
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "select" => {
            check_fields(
                input,
                &["route", "active", "allow_preview", "model_override"],
            )?;
            // optionals validated before required route/active
            let allow_preview = match input.get("allow_preview") {
                None => true,
                Some(v) => v.as_bool().ok_or_else(|| {
                    err(format!("allow_preview must be a boolean, got {}", shape(v)))
                })?,
            };
            let over_owned = match input.get("model_override") {
                None => None,
                Some(v) => {
                    let s = v.as_str().ok_or_else(|| {
                        err(format!("model_override must be a string, got {}", shape(v)))
                    })?;
                    if s.is_empty() || padded(s) {
                        return Err(err("model_override must be a non-empty unpadded string"));
                    }
                    identity(s, "model_override")?;
                    Some(s.to_string())
                }
            };
            let route = text_of(input, "route")?;
            if padded(&route) {
                return Err(err("route must not be padded"));
            }
            identity(&route, "route")?;
            let chain = ROUTE_CHAINS
                .iter()
                .find(|(k, _)| *k == route)
                .map(|(_, v)| *v)
                .ok_or_else(|| err(format!("unknown route {}", echo(&route))))?;
            let active_arr = field(input, "active")?.as_array().ok_or_else(|| {
                err(format!(
                    "active must be an array, got {}",
                    shape(&input["active"])
                ))
            })?;
            if active_arr.len() > 100_000 {
                return Err(err("active exceeds 100000 entries"));
            }
            // Borrowed validation with a total-text budget (Wave108):
            // str_list cloned up to 100k x 4096 chars before any check.
            let mut active: Vec<&str> = Vec::with_capacity(active_arr.len());
            let mut total_text = 0usize;
            let mut seen_active = std::collections::HashSet::new();
            for (i, v) in active_arr.iter().enumerate() {
                let a = v.as_str().ok_or_else(|| {
                    err(format!("active[{i}] must be a string, got {}", shape(v)))
                })?;
                // Wave144: duplicate active model ids accepted.
                if !seen_active.insert(a.to_string()) {
                    return Err(err("active entries must be unique"));
                }
                if a.trim().is_empty() || padded(a) {
                    return Err(err("active entries must be non-blank and unpadded"));
                }
                identity(a, "active entries")?;
                total_text = total_text.saturating_add(a.len());
                if total_text > 10_000_000 {
                    return Err(err("active exceeds 10000000 total bytes"));
                }
                active.push(a);
            }
            if let Some(over) = over_owned.as_deref() {
                if !active.contains(&over) {
                    return Ok(serde_json::json!({"ok": false, "error":
                        format!("--model '{over}' is not active on Groq right now")}));
                }
                if !allow_preview && PREVIEW.contains(&over) {
                    return Ok(serde_json::json!({"ok": false, "error":
                        format!("--model '{over}' is a preview model; use --allow-preview or pick a stable model")}));
                }
                return Ok(serde_json::json!({"ok": true, "model": over, "chain": chain}));
            }
            for cand in chain {
                if !active.contains(cand) {
                    continue;
                }
                if !allow_preview && PREVIEW.contains(cand) {
                    continue;
                }
                return Ok(serde_json::json!({"ok": true, "model": cand, "chain": chain}));
            }
            // bounded echo: full list only when small (pinned format),
            // otherwise a counted summary
            let listing = if active.len() <= 16 {
                // Bounded echo (Wave108): 16 x 4096 chars verbatim before.
                active
                    .iter()
                    .map(|a| {
                        let t: String = a.chars().take(64).collect();
                        if t.len() < a.len() {
                            format!("'{t}\u{2026}'")
                        } else {
                            format!("'{t}'")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                format!("{} entries", active.len())
            };
            Ok(serde_json::json!({"ok": false, "error": format!(
                "No available model for route='{route}' allow_preview={}. Active: [{}]",
                if allow_preview { "True" } else { "False" },
                listing)}))
        }
        "payload" => {
            check_fields(
                input,
                &[
                    "model",
                    "system",
                    "prompt",
                    "max_tokens",
                    "temperature",
                    "json_mode",
                ],
            )?;
            let max_tokens = match input.get("max_tokens") {
                None => 2048,
                Some(v) => v
                    .as_u64()
                    .filter(|n| (1..=1_000_000).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "max_tokens must be an integer in 1..=1000000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let temperature = match input.get("temperature") {
                None => 0.2,
                Some(_) => {
                    let t = num(input, "temperature")?;
                    if !(0.0..=2.0).contains(&t) {
                        return Err(err("temperature must be between 0 and 2"));
                    }
                    if t == 0.0 {
                        0.0
                    } else {
                        t
                    }
                }
            };
            let json_mode = match input.get("json_mode") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err(format!("json_mode must be a boolean, got {}", shape(v))))?,
            };
            let model = text_of(input, "model")?;
            if model.is_empty() || padded(&model) {
                return Err(err("model must be non-empty and unpadded"));
            }
            identity(&model, "model")?;
            cap_str(&text_of(input, "system")?, "system")?;
            cap_str(&text_of(input, "prompt")?, "prompt")?;
            let mut p = serde_json::json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": text_of(input, "system")?},
                    {"role": "user", "content": text_of(input, "prompt")?}],
                "max_tokens": max_tokens,
                "temperature": temperature});
            if json_mode {
                p["response_format"] = serde_json::json!({"type": "json_object"});
            }
            Ok(p)
        }
        "routes" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({
            "route_chains": ROUTE_CHAINS.iter().map(|(k, v)|
                serde_json::json!({"route": k, "chain": v})).collect::<Vec<_>>(),
            "system_prompts": SYSTEM_PROMPTS.iter().map(|(k, v)|
                serde_json::json!({"route": k, "system": v})).collect::<Vec<_>>(),
            "preview_models": PREVIEW,
            "stable_models": ["llama-3.3-70b-versatile", "openai/gpt-oss-120b"]}))
        }
        "retry_sleep" => {
            check_fields(input, &["attempt", "retries"])?;
            let retries = match input.get("retries") {
                None => 0,
                Some(v) => v.as_u64().ok_or_else(|| {
                    err(format!(
                        "retries must be a non-negative integer, got {}",
                        shape(v)
                    ))
                })?,
            };
            let attempt = field(input, "attempt")?.as_u64().ok_or_else(|| {
                err(format!(
                    "attempt must be a non-negative integer, got {}",
                    shape(&input["attempt"])
                ))
            })?;
            if attempt < retries && attempt > 63 {
                return Err(err("attempt too large: 2^attempt overflows u64"));
            }
            Ok(serde_json::json!({"sleep_secs": if attempt < retries {
                Value::from(2u64.pow(attempt as u32)) } else { Value::Null }}))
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
        name: "groq-tool".to_string(),
        codon: "gt".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq route-based model delegation kernel (scripts/groq_tool.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "select".to_string(),
                description: "select_model route chain walk; canonical route/model identity, unique active entries, 10000000 total active text".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["route","active"],"properties":{"route":{"type":"string","minLength":1,"maxLength":4096,"enum":["scout","json","code","reason","critic","fallback"]},"active":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"allow_preview":{"type":"boolean","default":true},"model_override":{"type":"string","minLength":1,"maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat payload construction".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["model","prompt","system"],"properties":{"model":{"type":"string","minLength":1,"maxLength":4096},"system":{"type":"string","maxLength":1000000},"prompt":{"type":"string","maxLength":1000000},"max_tokens":{"type":"integer","minimum":1,"maximum":1000000,"default":2048},"temperature":{"type":"number","minimum":0,"maximum":2,"default":0.2},"json_mode":{"type":"boolean","default":false}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "routes".to_string(),
                description: "Route chains and system prompts".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "retry_sleep".to_string(),
                description: "Exponential retry sleep 2^attempt; attempt <= 63 when attempt < retries, 2^attempt u64 budget".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["attempt"],"properties":{"attempt":{"type":"integer","minimum":0},"retries":{"type":"integer","minimum":0,"default":0}}}),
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
