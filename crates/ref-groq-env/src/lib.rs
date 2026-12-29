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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        // load_groq_env parse loop; file contents caller-supplied in order.
        "parse" => {
            let mut env: serde_json::Map<String, Value> =
                input["existing"].as_object().cloned().unwrap_or_default();
            for text in str_list(&input["texts"])? {
                for raw in text.lines() {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with('#') || !line.contains('=') {
                        continue;
                    }
                    let (key, val) = line.split_once('=').unwrap();
                    let key = key.trim();
                    if !ALLOW.contains(&key) {
                        continue;
                    }
                    // Python: val.strip().strip('"').strip("'") — strip chars.
                    let v = val.trim().trim_matches('"').trim_matches('\'');
                    env.entry(key.to_string())
                        .or_insert_with(|| Value::String(v.to_string()));
                }
            }
            Ok(serde_json::json!({"env": Value::Object(env)}))
        }
        "paths" => {
            let home = input["home"].as_str().unwrap_or("");
            let secret = input["secret_env"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| format!("{home}/.config/lucidota/secrets.env"));
            let mut paths = vec![secret];
            let flag = input["load_dotenv"].as_str().unwrap_or("").to_lowercase();
            if ["1", "true", "yes", "on"].contains(&flag.as_str()) {
                paths.push(format!("{}/.env", input["root"].as_str().unwrap_or("")));
            }
            Ok(serde_json::json!({"env_paths": paths}))
        }
        "key_file" => {
            let mut env: serde_json::Map<String, Value> =
                input["existing"].as_object().cloned().unwrap_or_default();
            if let Some(text) = input["text"].as_str() {
                env.entry("GROQ_API_KEY".to_string())
                    .or_insert_with(|| Value::String(text.trim().to_string()));
            }
            Ok(serde_json::json!({"env": Value::Object(env)}))
        }
        _ => Err(err(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["texts", "existing"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "paths".to_string(),
                description: "Env file path resolution order".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "key_file".to_string(),
                description: "Explicit key-file setdefault (never /tmp implicit)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["existing"]}),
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
