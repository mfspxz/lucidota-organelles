//! ref-batch-launcher (codon `bl`) — port of remote-migrations/diogenes/scripts/groq_batch_launcher.py (A70)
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

fn py_json_sorted_compact(v: &Value) -> String {
    // json.dumps(sort_keys=True, separators=(",",":")) ensure_ascii=True.
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if n.is_i64() || n.is_u64() {
                    n.to_string()
                } else if f == f.trunc() && f.abs() < 1e16 {
                    format!("{f:.1}")
                } else {
                    format!("{f}")
                }
            } else {
                n.to_string()
            }
        }
        Value::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c if (c as u32) < 0x7f => out.push(c),
                    c if (c as u32) <= 0xffff => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c => {
                        let x = c as u32 - 0x10000;
                        out.push_str(&format!(
                            "\\u{:04x}\\u{:04x}",
                            0xd800 + (x >> 10),
                            0xdc00 + (x & 0x3ff)
                        ));
                    }
                }
            }
            out.push('"');
            out
        }
        Value::Array(a) => format!(
            "[{}]",
            a.iter()
                .map(py_json_sorted_compact)
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!(
                        "{}:{}",
                        py_json_sorted_compact(&Value::String((*k).clone())),
                        py_json_sorted_compact(&o[*k])
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "plan" => {
            let batches = input["batches"]
                .as_array()
                .ok_or_else(|| err("batches array required"))?;
            let maxw = input["max_cloud_workers"].as_i64().unwrap_or(24).max(1);
            let selected = (batches.len().max(1) as i64).min(maxw);
            Ok(serde_json::json!({"launch_count": batches.len(),
                "selected_workers": selected, "batches": batches}))
        }
        "command" => {
            let task = py_json_sorted_compact(&input["batch"]);
            let mut cmd = vec![
                input["python"].as_str().unwrap_or("python3").to_string(),
                "scripts/groq_goal_delegate.py".into(),
                "--kind".into(),
                "code-slice".into(),
                "--task".into(),
                task,
                "--model".into(),
                input["model"]
                    .as_str()
                    .unwrap_or("llama-3.1-8b-instant")
                    .into(),
                "--max-tokens".into(),
                input["max_tokens"].as_u64().unwrap_or(256).to_string(),
                "--json".into(),
            ];
            if input["execute"].as_bool().unwrap_or(false) {
                cmd.push("--execute".into());
            }
            Ok(serde_json::json!({"cmd": cmd,
                "env_setdefault": {"GROQ_LOAD_DOTENV": "1"}}))
        }
        "parse_launch" => {
            let stdout = text_of(input, "stdout")?;
            let stderr = input["stderr"].as_str().unwrap_or("");
            let report_path = stdout
                .lines()
                .find(|l| l.starts_with("REPORT_PATH="))
                .map(|l| l.split_once('=').unwrap().1.trim().to_string())
                .unwrap_or_default();
            let mut blockers: Vec<Value> = Vec::new();
            let mut subreceipt = serde_json::json!({});
            if !report_path.is_empty() {
                match input.get("subreceipt") {
                    Some(sr) if sr.is_object() => {
                        subreceipt = sr.clone();
                        if let Some(b) = sr["blockers"].as_array() {
                            blockers.extend(b.iter().cloned());
                        }
                    }
                    _ => blockers.push(Value::String("subreceipt_parse_failed".into())),
                }
            }
            let tail = |s: &str| -> String {
                let chars: Vec<char> = s.chars().collect();
                chars[chars.len().saturating_sub(2000)..].iter().collect()
            };
            Ok(serde_json::json!({
                "returncode": input["returncode"].as_i64().unwrap_or(124),
                "elapsed_ms": input["elapsed_ms"],
                "report_path": report_path, "subreceipt": subreceipt,
                "blockers": blockers,
                "stdout_tail": tail(&stdout), "stderr_tail": tail(stderr),
                "batch_size": input["batch_size"]}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "batch-launcher".to_string(), codon: "bl".to_string(),
        version: "1.0.0".to_string(), description: "Reference Groq batch launcher plan/command kernel (scripts/groq_batch_launcher.py port)".to_string(),
        contracts: vec![Contract { op: "plan".to_string(), description: "plan_launches worker selection".to_string(), input_schema: serde_json::json!({"type":"object","required":["batches"]}), mutation_class: None, required_capability: None },
Contract { op: "command".to_string(), description: "Delegate subprocess command for one batch".to_string(), input_schema: serde_json::json!({"type":"object","required":["batch"]}), mutation_class: None, required_capability: None },
Contract { op: "parse_launch".to_string(), description: "Parse delegate stdout into launch record".to_string(), input_schema: serde_json::json!({"type":"object","required":["stdout"]}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
