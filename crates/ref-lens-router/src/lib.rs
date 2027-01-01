//! ref-lens-router (codon `tr`) — exact port of
//! remote-migrations/diogenes/ALGOS/ternary_lens_router.py
//! (batch6 lane S). ReadOnly, Proven.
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

/// Wave143: extended invisible set (variation selectors incl.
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
/// Wave143: name the actual JSON shape; missing vs null vs mistyped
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
fn validate_value(v: &Value) -> Result<(), OrganelleError> {
    // Iterative: py_json recursion and cloning need bounded depth/nodes.
    let mut stack: Vec<(&Value, usize)> = vec![(v, 1)];
    let mut nodes = 0usize;
    let mut total_chars = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        if depth > 100 {
            return Err(err("value nesting exceeds depth 100"));
        }
        nodes += 1;
        if nodes > 100_000 {
            return Err(err("value exceeds 100000 nodes"));
        }
        match cur {
            Value::String(s) => {
                // Chars, not bytes: schema maxLength counts chars, and
                // multibyte text under the char cap was rejected (Wave108).
                let n = s.chars().count();
                total_chars = total_chars.saturating_add(n);
                if n > 1_000_000 || total_chars > 1_000_000 {
                    return Err(err("value exceeds 1000000 total chars"));
                }
            }
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => {
                for (k, x) in o {
                    let n = k.chars().count();
                    total_chars = total_chars.saturating_add(n);
                    if n > 1_000_000 || total_chars > 1_000_000 {
                        return Err(err("value exceeds 1000000 total chars"));
                    }
                    stack.push((x, depth + 1));
                }
            }
            _ => {}
        }
    }
    Ok(())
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
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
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

use sha2::{Digest, Sha256};
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[allow(dead_code)]
fn py_json_str(s: &str) -> String {
    // CPython json.dumps ensure_ascii=True string escaping.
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
/// CPython float repr as used by json.dumps (Wave108: serde Number
/// printed 1e20/1e-5 where Python prints 1e+20/1e-05, so payload hashes
/// diverged from the Python original for exponent-range floats).
fn py_float(x: f64) -> String {
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let ax = x.abs();
    if (1e-4..1e16).contains(&ax) {
        let s = format!("{x}");
        if s.contains('.') || s.contains('e') {
            s
        } else {
            format!("{s}.0")
        }
    } else {
        let s = format!("{x:e}");
        let (mant, exp) = s.split_once('e').unwrap();
        let exp: i32 = exp.parse().unwrap();
        format!("{mant}e{exp:+03}")
    }
}
#[allow(dead_code)]
fn py_json(v: &Value, compact: bool) -> String {
    // CPython json.dumps(sort_keys=True): compact=separators=(",", ":"),
    // else default separators (", ", ": "). Float repr: serde_json shortest
    // (matches CPython for the finite values hashed here).
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                n.to_string()
            } else {
                py_float(n.as_f64().unwrap())
            }
        }
        Value::String(s) => py_json_str(s),
        Value::Array(a) => format!(
            "[{}]",
            a.iter()
                .map(|x| py_json(x, compact))
                .collect::<Vec<_>>()
                .join(if compact { "," } else { ", " })
        ),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!(
                        "{}{}{}",
                        py_json_str(k),
                        if compact { ":" } else { ": " },
                        py_json(&o[*k], compact)
                    ))
                    .collect::<Vec<_>>()
                    .join(if compact { "," } else { ", " })
            )
        }
    }
}

fn payload(input: &Value) -> Value {
    serde_json::json!({"raw_command": input["raw_command"],
        "normalized_intent": input["normalized_intent"],
        "context": input["context"] })
}
fn payload_hash(input: &Value) -> String {
    sha256_hex(py_json(&payload(input), true).as_bytes())
}
fn primitive_id(input: &Value) -> i64 {
    let digest = payload_hash(input);
    i64::from_str_radix(&digest[..8], 16).unwrap() % 25
}
fn validate_input(input: &Value) -> Result<(), OrganelleError> {
    // Optionals first: mistyped dims/dry_run/created_at were masked by
    // missing/malformed required fields.
    if let Some(v) = input.get("dims") {
        if v.as_i64().filter(|d| (1..=32).contains(d)).is_none() {
            return Err(err(format!(
                "dims: expected integer 1..=32, got {}",
                shape(v)
            )));
        }
    }
    if let Some(v) = input.get("dry_run") {
        if !v.is_boolean() {
            return Err(err(format!("dry_run: expected boolean, got {}", shape(v))));
        }
    }
    if let Some(v) = input.get("created_at") {
        let ok = v
            .as_str()
            .map(|s| {
                s.chars().count() <= 4096 && !s.chars().any(|c| c.is_control() || is_invisible(c))
            })
            .unwrap_or(false);
        if !ok {
            return Err(err(format!(
                "created_at: expected string <=4096 chars without control or invisible characters, got {}",
                shape(v)
            )));
        }
    }
    for key in ["raw_command", "normalized_intent"] {
        // NUL rejected: the ternary digest joins raw\0intent\0context, so
        // embedded NULs made distinct pairs hash identically (Wave108).
        let v = field(input, key)?;
        match v.as_str() {
            Some(s) if s.chars().count() <= 1_000_000 && !s.contains('\u{0}') => {}
            _ => {
                return Err(err(format!(
                    "{key}: expected string <=1000000 chars, no NUL, got {}",
                    shape(v)
                )))
            }
        }
    }
    let context = field(input, "context")?;
    validate_value(context)?;
    if let Some(v) = input.get("db_check") {
        if !v.is_null() {
            validate_value(v)?;
        }
    }
    if !context.is_object() {
        return Err(err(format!(
            "context: expected object, got {}",
            shape(context)
        )));
    }
    Ok(())
}
fn ternary_vector(input: &Value) -> Vec<i64> {
    let dims = input["dims"].as_i64().unwrap_or(12) as usize;
    let raw = format!(
        "{}\0{}\0{}",
        input["raw_command"].as_str().unwrap_or(""),
        input["normalized_intent"].as_str().unwrap_or(""),
        py_json(&input["context"], false)
    );
    let digest = Sha256::digest(raw.as_bytes());
    (0..dims).map(|i| (digest[i] % 3) as i64 - 1).collect()
}
fn confidence(input: &Value) -> i64 {
    let mut base = 4500;
    if !input["normalized_intent"]
        .as_str()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        base += 1800;
    }
    if !input["raw_command"]
        .as_str()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        base += 1200;
    }
    if input["context"]
        .as_object()
        .map(|o| !o.is_empty())
        .unwrap_or(false)
    {
        base += 800;
    }
    base.clamp(0, 9900)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "payload_hash" | "primitive_id" | "confidence" => {
            &["raw_command", "normalized_intent", "context"]
        }
        "ternary_vector" => &["raw_command", "normalized_intent", "context", "dims"],
        "route_stub" => &[
            "raw_command",
            "normalized_intent",
            "context",
            "dims",
            "dry_run",
            "created_at",
            "db_check",
        ],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    validate_input(input)?;
    match op {
        "payload_hash" => Ok(serde_json::json!({"payload_sha256": payload_hash(input)})),
        "primitive_id" => Ok(serde_json::json!({"primitive_id": primitive_id(input)})),
        "ternary_vector" => Ok(serde_json::json!({"ternary_vector": ternary_vector(input)})),
        "confidence" => Ok(serde_json::json!({"confidence_bps": confidence(input)})),
        "route_stub" => Ok(serde_json::json!({
            "schema": "lucidota.ternary_router.v0.stub",
            "status": "STUB_BACKEND_NOT_WIRED",
            "dry_run": input["dry_run"].as_bool().unwrap_or(false),
            "payload_sha256": payload_hash(input),
            "primitive_id": primitive_id(input),
            "ternary_vector": ternary_vector(input),
            "confidence_bps": confidence(input),
            "backend": {"fairyfuse": "STUB", "bitnet_path": "STUB",
                "fast_path_claim": false,
                "reason": "No real low-bit backend wired or benchmarked for selected lens."},
            "db_check": if input["db_check"].is_null() {
                serde_json::json!({"checked": false,
                    "reason": "dry-run: DB schema check skipped"})
            } else { input["db_check"].clone() },
            "created_at": input["created_at"].as_str().unwrap_or("") })),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "lens-router".to_string(),
        codon: "tr".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference ternary lens router organelle (ALGOS ternary_lens_router.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "payload_hash".to_string(),
                description: "SHA256 of canonical payload; raw_command/normalized_intent string <=1000000 chars, no NUL; context object, depth at most 100, 100000 nodes, 1000000 total chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw_command","normalized_intent","context"],"properties":{"raw_command":{"type":"string","minLength":0,"maxLength":1000000},"normalized_intent":{"type":"string","minLength":0,"maxLength":1000000},"context":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "primitive_id".to_string(),
                description: "Stable primitive id 0..24; no NUL in command/intent; context depth at most 100, 100000 nodes, 1000000 total chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw_command","normalized_intent","context"],"properties":{"raw_command":{"type":"string","minLength":0,"maxLength":1000000},"normalized_intent":{"type":"string","minLength":0,"maxLength":1000000},"context":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "ternary_vector".to_string(),
                description: "Ternary vector from digest; dims default 12, no NUL; context depth at most 100, 100000 nodes, 1000000 total chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw_command","normalized_intent","context"],"properties":{"raw_command":{"type":"string","minLength":0,"maxLength":1000000},"normalized_intent":{"type":"string","minLength":0,"maxLength":1000000},"context":{"type":"object"},"dims":{"type":"integer","minimum":1,"maximum":32,"default":12}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "confidence".to_string(),
                description: "Confidence bps; no NUL; context depth at most 100, 100000 nodes, 1000000 total chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw_command","normalized_intent","context"],"properties":{"raw_command":{"type":"string","minLength":0,"maxLength":1000000},"normalized_intent":{"type":"string","minLength":0,"maxLength":1000000},"context":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "route_stub".to_string(),
                description: "Stub route output (composition); db_check any JSON value or null (depth at most 100, 100000 nodes, 1000000 total chars), created_at string <=4096 chars, no control or invisible characters, dry_run default false, no NUL".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw_command","normalized_intent","context"],"properties":{"raw_command":{"type":"string","minLength":0,"maxLength":1000000},"normalized_intent":{"type":"string","minLength":0,"maxLength":1000000},"context":{"type":"object"},"dims":{"type":"integer","minimum":1,"maximum":32,"default":12},"dry_run":{"type":"boolean","default":false},"created_at":{"type":"string","maxLength":4096,"default":""},"db_check":{"description":"db_check any JSON value or null, depth at most 100, 100000 nodes, 1000000 total chars"}}}),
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
