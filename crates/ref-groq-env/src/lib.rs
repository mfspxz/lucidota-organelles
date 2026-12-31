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

/// Wave102: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
/// Wave102: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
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
        .ok_or_else(|| err("object input required"))?;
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
    let env = input["existing"]
        .as_object()
        .ok_or_else(|| err("existing object required"))?;
    cap_len(env.len(), "existing")?;
    if env.values().any(|v| !v.is_string()) {
        return Err(err("existing env values must be strings"));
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
        Some(_) => Err(err(format!("{key} must be a non-empty unpadded string"))),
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
            let texts = input["texts"]
                .as_array()
                .ok_or_else(|| err("string array required"))?;
            cap_len(texts.len(), "texts")?;
            let mut total = 0usize;
            for t in texts {
                let t = t.as_str().ok_or_else(|| err("string array required"))?;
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
                Some(_) => return Err(err("load_dotenv must be a string")),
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
                let text = text.as_str().ok_or_else(|| err("text must be a string"))?;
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["texts","existing"],"properties":{"existing":{"type":"object","additionalProperties":{"type":"string"}},"texts":{"type":"array","items":{"type":"string","maxLength":1000000},"maxItems":100000}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "paths".to_string(),
                description: "Env file path resolution order".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"home":{"type":"string","minLength":1,"maxLength":4096},"secret_env":{"type":"string","minLength":1,"maxLength":4096},"load_dotenv":{"type":"string"},"root":{"type":"string","minLength":1,"maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "key_file".to_string(),
                description: "Explicit key-file setdefault (never /tmp implicit)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["existing"],"properties":{"existing":{"type":"object","additionalProperties":{"type":"string"}},"text":{"type":"string","minLength":1,"maxLength":1000000}}}),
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
