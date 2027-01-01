//! ref-groq-env (codon `ge`) — port of remote-migrations/diogenes/scripts/groq_env.py (A73)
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

/// Wave139: extended invisible set (variation selectors incl.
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
/// Wave139: name the actual JSON shape; non-object inputs and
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
/// Wave139: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave102: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
    // Wave139: missing vs null vs mistyped distinct; integers beyond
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
    // Wave139: missing vs null vs mistyped distinct.
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const ALLOW: [&str; 4] = [
    "GROQ_API_KEY",
    "GROQ_BASE_URL",
    "GROQ_MODEL",
    "GROQ_GOAL_MODEL",
];

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
fn existing_env(input: &Value) -> Result<serde_json::Map<String, Value>, OrganelleError> {
    let env_v = field(input, "existing")?;
    let env = env_v
        .as_object()
        .ok_or_else(|| err(format!("existing: expected object, got {}", shape(env_v))))?;
    cap_len(env.len(), "existing")?;
    for (k, v) in env {
        if !v.is_string() {
            return Err(err(format!(
                "existing.{}: expected string, got {}",
                echo(k),
                shape(v)
            )));
        }
    }
    // Wave102: total text budget before cloning/echoing whole.
    let total: usize = env
        .iter()
        .map(|(k, v)| k.len() + v.as_str().map(|s| s.len()).unwrap_or(0))
        .sum();
    if total > 10_000_000 {
        return Err(err("existing total text exceeds 10000000 budget"));
    }
    Ok(env.clone())
}
fn opt_nonempty_str(input: &Value, key: &str) -> Result<Option<String>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        // Wave102: canonical path identity; bidi/invisible lookalikes
        // and unbounded paths passed into env_paths.
        Some(Value::String(s)) if canonical(s) => Ok(Some(s.clone())),
        Some(Value::String(_)) => Err(err(format!(
            "{key}: non-empty unpadded canonical string required"
        ))),
        Some(v) => Err(err(format!("{key}: expected string, got {}", shape(v)))),
    }
}
fn setdefault_real(env: &mut serde_json::Map<String, Value>, key: &str, value: String) {
    // An empty/blank existing placeholder must not setdefault-block a
    // real value, same rule as empty values in later files (wave68).
    match env.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => {}
        _ => {
            env.insert(key.to_string(), Value::String(value));
        }
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        // load_groq_env parse loop; file contents caller-supplied in order.
        "parse" => {
            check_fields(input, &["existing", "texts"])?;
            let mut env = existing_env(input)?;
            // Wave102: count cap + total budget on borrowed texts
            // before cloning; a mistyped element masked the cap and
            // 100k x 1MB texts had no total bound.
            let texts_v = field(input, "texts")?;
            let texts = texts_v
                .as_array()
                .ok_or_else(|| err(format!("texts: expected array, got {}", shape(texts_v))))?;
            cap_len(texts.len(), "texts")?;
            let mut total = 0usize;
            for (ti, t) in texts.iter().enumerate() {
                let t = t.as_str().ok_or_else(|| {
                    err(format!("texts[{ti}]: expected string, got {}", shape(t)))
                })?;
                if t.len() > 1_000_000 {
                    return Err(err("text exceeds 1000000 cap"));
                }
                total += t.len();
                if total > 10_000_000 {
                    return Err(err("texts total text exceeds 10000000 budget"));
                }
            }
            for text in texts.iter().map(|t| t.as_str().unwrap()) {
                for raw in text.lines() {
                    let line = raw.trim().trim_start_matches('\u{feff}').trim();
                    if line.is_empty() || line.starts_with('#') || !line.contains('=') {
                        continue;
                    }
                    let (key, val) = line.split_once('=').unwrap();
                    let key = key.trim();
                    let key = key.strip_prefix("export ").map(str::trim).unwrap_or(key);
                    if !ALLOW.contains(&key) {
                        continue;
                    }
                    // Python: val.strip().strip('"').strip("'") — strip chars.
                    let v = val.trim().trim_matches('"').trim_matches('\'');
                    // An empty placeholder must not setdefault-block a
                    // real value in a later file.
                    if v.is_empty() {
                        continue;
                    }
                    setdefault_real(&mut env, key, v.to_string());
                }
            }
            Ok(serde_json::json!({"env": Value::Object(env)}))
        }
        "paths" => {
            check_fields(input, &["home", "secret_env", "load_dotenv", "root"])?;
            let home = opt_nonempty_str(input, "home")?;
            let secret = match opt_nonempty_str(input, "secret_env")? {
                Some(s) => s,
                None => format!(
                    "{}/.config/lucidota/secrets.env",
                    home.ok_or_else(|| err("home required when secret_env absent"))?
                ),
            };
            let mut paths = vec![secret];
            let flag = match input.get("load_dotenv") {
                None => String::new(),
                Some(Value::String(s)) => s.trim().to_lowercase(),
                Some(v) => {
                    return Err(err(format!(
                        "load_dotenv: expected string, got {}",
                        shape(v)
                    )))
                }
            };
            if ["1", "true", "yes", "on"].contains(&flag.as_str()) {
                let root = opt_nonempty_str(input, "root")?
                    .ok_or_else(|| err("root required when load_dotenv is set"))?;
                paths.push(format!("{root}/.env"));
            } else if input.get("root").is_some() {
                opt_nonempty_str(input, "root")?;
            }
            Ok(serde_json::json!({"env_paths": paths}))
        }
        "key_file" => {
            check_fields(input, &["existing", "text"])?;
            let mut env = existing_env(input)?;
            if let Some(text) = input.get("text") {
                let text = text
                    .as_str()
                    .ok_or_else(|| err(format!("text: expected string, got {}", shape(text))))?;
                if text.len() > 1_000_000 {
                    return Err(err("text exceeds 1000000 cap"));
                }
                let text = text.trim();
                if text.is_empty() {
                    return Err(err("text must be non-empty when present"));
                }
                if text.chars().any(char::is_whitespace) {
                    return Err(err("text must not contain whitespace"));
                }
                setdefault_real(&mut env, "GROQ_API_KEY", text.to_string());
            }
            Ok(serde_json::json!({"env": Value::Object(env)}))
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
        name: "groq-env".to_string(),
        codon: "ge".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq env loader kernel (scripts/groq_env.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "parse".to_string(),
                description: "Parse env-file texts with allowlist + setdefault semantics"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["texts","existing"],"properties":{"existing":{"type":"object","description":"handler-enforced: at most 100000 entries, 10000000 total text budget","additionalProperties":{"type":"string"}},"texts":{"type":"array","description":"handler-enforced: 10000000 total text budget","items":{"type":"string","maxLength":1000000},"maxItems":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "paths".to_string(),
                description: "Env file path resolution order".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"home":{"type":"string","minLength":1,"maxLength":4096},"secret_env":{"type":"string","minLength":1,"maxLength":4096},"load_dotenv":{"type":"string"},"root":{"type":"string","minLength":1,"maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "key_file".to_string(),
                description: "Explicit key-file setdefault (never /tmp implicit)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["existing"],"properties":{"existing":{"type":"object","additionalProperties":{"type":"string"}},"text":{"type":"string","minLength":1,"maxLength":1000000,"description":"handler-enforced: trimmed, non-empty, no internal whitespace"}}}),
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
