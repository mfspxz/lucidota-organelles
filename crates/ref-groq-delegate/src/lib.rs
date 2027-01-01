//! ref-groq-delegate (codon `dg`) — port of remote-migrations/diogenes/scripts/groq_goal_delegate.py (A74)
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

fn py_json_compact(v: &Value) -> String {
    // json.dumps(separators=(',',':')) with insertion order = serde Map
    // order as supplied (serde_json preserves input order here).
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                n.to_string()
            } else if let Some(f) = n.as_f64() {
                if f == 0.0 {
                    if f.is_sign_negative() {
                        "-0.0".into()
                    } else {
                        "0.0".into()
                    }
                } else {
                    // Python repr(float): scientific iff exp < -4 or >= 16.
                    let sci = format!("{f:e}");
                    let (mant, exp) = sci.split_once('e').unwrap();
                    let exp: i32 = exp.parse().unwrap();
                    if (-4..16).contains(&exp) {
                        if f == f.trunc() {
                            format!("{f:.1}")
                        } else {
                            format!("{f}")
                        }
                    } else {
                        format!("{mant}e{}{:02}", if exp < 0 { "-" } else { "+" }, exp.abs())
                    }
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
                    '\u{08}' => out.push_str("\\b"),
                    '\u{0c}' => out.push_str("\\f"),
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
            a.iter().map(py_json_compact).collect::<Vec<_>>().join(",")
        ),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!(
                    "{}:{}",
                    py_json_compact(&Value::String(k.clone())),
                    py_json_compact(v)
                ))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn check_depth(v: &Value) -> Result<(), OrganelleError> {
    // Iterative: py_json_compact recurses and a deeply nested ontology
    // overflowed the stack. Bound depth and node count before serializing.
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    let mut nodes = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if depth > 128 || nodes > 100_000 {
            return Err(err("ontology too deep or too large"));
        }
        match cur {
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => stack.extend(o.values().map(|x| (x, depth + 1))),
            _ => {}
        }
    }
    Ok(())
}

/// Wave141: extended invisible set (variation selectors incl.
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
/// Wave141: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave107: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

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
fn cap_chars(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 char cap")));
    }
    Ok(())
}
/// Wave141: duplicate object keys in caller-supplied JSON text were
/// silently last-wins; reject them at any depth.
struct StrictValue(Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {}",
                            echo(&k)
                        )));
                    }
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}
fn parse_strict(s: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str::<StrictValue>(s).map(|StrictValue(v)| v)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "prompt" => {
            check_fields(input, &["kind", "ontology", "task", "files"])?;
            // Optional files first: mistyped optional not masked by
            // missing/malformed required fields. Caps from shape, before
            // cloning strings.
            let files: Vec<String> = match input.get("files") {
                None => Vec::new(),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("files: expected string array, got {}", shape(v)))
                    })?;
                    cap_len(a.len(), "files")?;
                    let mut seen = std::collections::HashSet::new();
                    let mut out = Vec::new();
                    for (fi, f) in a.iter().enumerate() {
                        let f = f.as_str().ok_or_else(|| {
                            err(format!("files[{fi}]: expected string, got {}", shape(f)))
                        })?;
                        if !canonical(f) || f.contains(',') {
                            return Err(err(format!(
                                "files[{fi}] must be canonical comma-free file paths identity"
                            )));
                        }
                        if !seen.insert(f.to_string()) {
                            return Err(err(format!(
                                "files[{fi}] duplicate; unique files required"
                            )));
                        }
                        out.push(f.to_string());
                    }
                    out
                }
            };
            if files.iter().map(|f| f.chars().count()).sum::<usize>() > 1_000_000 {
                return Err(err("files exceeds 1000000 char cap"));
            }
            let kind = text_of(input, "kind")?;
            if !canonical(&kind) {
                return Err(err("kind must be non-blank"));
            }
            let task = text_of(input, "task")?;
            cap_chars(&task, "task")?;
            if task.trim().is_empty() {
                return Err(err("task must be non-blank"));
            }
            let onto_v = field(input, "ontology")?;
            let onto = match onto_v {
                Value::String(s) => {
                    cap_chars(s, "ontology")?;
                    let parsed: Value = parse_strict(s).map_err(|e| {
                        if e.to_string().contains("duplicate") {
                            err("ontology: duplicate keys in ontology string rejected")
                        } else {
                            err("ontology string must be JSON object")
                        }
                    })?;
                    if !parsed.is_object() {
                        return Err(err(format!(
                            "ontology: expected JSON object string, got {} in string",
                            shape(&parsed)
                        )));
                    }
                    check_depth(&parsed)?;
                    s.clone()
                }
                Value::Object(_) => {
                    check_depth(onto_v)?;
                    py_json_compact(onto_v)
                }
                v => {
                    return Err(err(format!(
                        "ontology: expected object or JSON-object string, got {}",
                        shape(v)
                    )))
                }
            };
            cap_chars(&onto, "ontology")?;
            let files_s = if files.is_empty() {
                "none specified".to_string()
            } else {
                files.join(", ")
            };
            let body = format!("You are a bounded LUCIDOTA Groq worker. Do exactly this {} slice, no repo mutation.\nONTOLOGY: {}\nTASK: {}\nFILES: {}\nRULES: local-first; no VRAM; no secrets; no completion claims without proof; keep answer terse.\nReturn JSON only: {{\"summary\":\"\",\"findings\":[],\"commands_to_run\":[],\"safe_patch_plan\":[],\"blockers\":[],\"next_small_step\":\"\"}}",
                kind, onto, task, files_s);
            Ok(
                serde_json::json!({"prompt": body, "prompt_sha256": sha256_hex(body.as_bytes()),
                "prompt_chars": body.chars().count()}),
            )
        }
        "sha" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            cap_chars(&text, "text")?;
            Ok(serde_json::json!({"sha256": sha256_hex(text.as_bytes())}))
        }
        "parse_result" => {
            check_fields(input, &["stdout", "subreceipt"])?;
            // Optional subreceipt first: mistyped optional not masked by
            // missing stdout; payload bounded before cloning into output.
            if let Some(sd) = input.get("subreceipt") {
                if !sd.is_object() {
                    return Err(err(format!(
                        "subreceipt: expected object, got {}",
                        shape(sd)
                    )));
                }
                if serde_json::to_string(sd)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 4096
                {
                    return Err(err("subreceipt exceeds 4096 payload cap"));
                }
            }
            let stdout = text_of(input, "stdout")?;
            cap_chars(&stdout, "stdout")?;
            let mut sub: Option<String> = stdout
                .lines()
                .find(|l| l.starts_with("RECEIPT_PATH="))
                .map(|l| l.split_once('=').unwrap().1.trim().to_string())
                .filter(|s| !s.is_empty());
            let mut data = serde_json::json!({});
            if sub.is_none() {
                for line in stdout
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty())
                    .rev()
                {
                    if line.starts_with('{') {
                        if let Ok(v) = parse_strict(line) {
                            data = v;
                            break;
                        }
                    }
                }
                sub = data["visible_response"]["receipt_path"]
                    .as_str()
                    .or_else(|| data["receipt_path"].as_str())
                    .or_else(|| data["report_path"].as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string());
            }
            // Wave107: receipt path is an identity echoed to callers;
            // it was unbounded with bidi/control intact.
            if let Some(p) = &sub {
                if !canonical(p) {
                    return Err(err("receipt path must be canonical and <=4096 chars"));
                }
            }
            // Subreceipt file content caller-supplied; merge {**data, **sd}.
            // Merge whenever supplied: dropping it when stdout carried no
            // receipt path silently lost caller data.
            {
                if let Some(sd) = input["subreceipt"].as_object() {
                    let mut merged = data.as_object().cloned().unwrap_or_default();
                    for (k, v) in sd {
                        merged.insert(k.clone(), v.clone());
                    }
                    data = Value::Object(merged);
                }
            }
            Ok(serde_json::json!({"subreceipt_path": sub, "data": data}))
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
        name: "groq-delegate".to_string(), codon: "dg".to_string(),
        version: "1.0.0".to_string(), description: "Reference Groq goal delegate prompt/receipt kernel (scripts/groq_goal_delegate.py port)".to_string(),
        contracts: vec![Contract { op: "prompt".to_string(), description: "Bounded worker prompt construction".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"task":{"type":"string","minLength":1,"maxLength":1000000},"kind":{"description":"canonical kind identity","type":"string","minLength":1,"maxLength":4096},"ontology":{"description":"ontology object or JSON-object string; duplicate keys in ontology string rejected; depth at most 128 and nodes at most 100000"},"files":{"description":"canonical comma-free file paths; unique files; 1000000 total file text","type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["task", "kind", "ontology"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "sha".to_string(), description: "sha256 hex of text".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000}},"required":["text"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "parse_result".to_string(), description: "model_runner_result stdout/subreceipt parsing".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"stdout":{"type":"string","maxLength":1000000},"subreceipt":{"description":"subreceipt object payload at most 4096; receipt path canonical identity","type":"object"}},"required":["stdout"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
