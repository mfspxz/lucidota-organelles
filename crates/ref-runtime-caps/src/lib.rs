//! ref-runtime-caps (codon `rc`) — exact port of
//! remote-migrations/diogenes/ALGOS/runtime_caps.py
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

pub const MAX_TEXT_CHARS: i64 = 20_000;
pub const MAX_JSON_CHARS: i64 = 8_000;
fn clamp_int(x: i64, lo: i64, hi: i64, name: &str) -> Result<i64, OrganelleError> {
    if x < lo || x > hi {
        return Err(err(format!("{name}={x} outside [{lo},{hi}]")));
    }
    Ok(x)
}
// Python json.dumps(sort_keys=True, default=str): separators (', ', ': '),
// ensure_ascii escapes. Float repr may differ from CPython; integers/strings/
// bools/null/containers exact.
fn py_json(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => py_str(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_json).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!("{}: {}", py_str(k), py_json(&o[*k])))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}
fn py_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x7f => out.push(c),
            c if (c as u32) <= 0xffff => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => {
                let v = c as u32 - 0x10000;
                out.push_str(&format!(
                    "\\u{:04x}\\u{:04x}",
                    0xd800 + (v >> 10),
                    0xdc00 + (v & 0x3ff)
                ));
            }
        }
    }
    out.push('"');
    out
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "constants" => Ok(serde_json::json!({
            "MAX_TEXT_CHARS": 20000, "MAX_JSON_CHARS": 8000, "MAX_LABELS": 64,
            "MAX_SPANS": 256, "MAX_ARRAY_ELEMS": 2000000, "MAX_DB_ROWS": 1000,
            "MAX_HIDDEN": 512, "MAX_DIM": 1024, "MAX_GA_DIM": 32,
            "MAX_FLUID_SLOTS": 256, "MAX_SUBSTEPS": 512, "MAX_EVIDENCE_REFS": 32,
            "MAX_REF_CHARS": 256, "MAX_RATIONALE": 512})),
        "clamp_int" => {
            let x = input["x"].as_i64().ok_or_else(|| {
                err(format!(
                    "{} must be int",
                    input["name"].as_str().unwrap_or("x")
                ))
            })?;
            Ok(serde_json::json!({"value": clamp_int(x,
                input["lo"].as_i64().ok_or_else(|| err("lo required"))?,
                input["hi"].as_i64().ok_or_else(|| err("hi required"))?,
                input["name"].as_str().unwrap_or("x"))?}))
        }
        "cap_text" => {
            let text = match &input["s"] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            let limit_in = input["limit"].as_i64().unwrap_or(MAX_TEXT_CHARS);
            let limit = clamp_int(limit_in, 0, MAX_TEXT_CHARS.max(limit_in), "limit")? as usize;
            let truncated = text.chars().count() > limit;
            Ok(
                serde_json::json!({"text": text.chars().take(limit).collect::<String>(),
                "truncated": truncated}),
            )
        }
        "bounded_payload" => {
            let mc_in = input["max_chars"].as_i64().unwrap_or(MAX_JSON_CHARS);
            let mc = clamp_int(mc_in, 0, MAX_JSON_CHARS.max(mc_in), "max_chars")? as usize;
            let payload = if input["payload"].is_null()
                || input["payload"] == serde_json::json!({})
                || input["payload"] == serde_json::json!([])
                || input["payload"] == Value::Bool(false)
                || input["payload"] == Value::String(String::new())
            {
                serde_json::json!({})
            } else {
                input["payload"].clone()
            };
            let raw = py_json(&payload);
            Ok(
                serde_json::json!({"text": raw.chars().take(mc).collect::<String>(),
                "truncated": raw.chars().count() > mc}),
            )
        }
        "array_budget" => {
            let max_elems = input["max_elems"].as_i64().unwrap_or(2_000_000);
            let total: i64 = input["sizes"]
                .as_array()
                .ok_or_else(|| err("sizes array required"))?
                .iter()
                .map(|v| v.as_i64().unwrap_or(0))
                .sum();
            if total > max_elems {
                return Err(err(format!("array budget exceeded: {total}>{max_elems}")));
            }
            Ok(serde_json::json!({"total": total, "max_elems": max_elems, "ok": true}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "runtime-caps".to_string(),
        codon: "rc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference runtime caps organelle (ALGOS runtime_caps.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "constants".to_string(),
                description: "Cap constants".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "clamp_int".to_string(),
                description: "Validate int within [lo, hi]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "lo", "hi", "name"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "cap_text".to_string(),
                description: "Cap text length (codepoints), report truncation".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["s"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "bounded_payload".to_string(),
                description: "Sorted-key JSON payload capped to max_chars".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["payload"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "array_budget".to_string(),
                description: "Reject array sizes over budget".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["sizes"]}),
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
