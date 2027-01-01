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

/// Wave142: extended invisible set (variation selectors incl.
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
/// Wave142: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave106: canonical identity (non-blank unpadded, <=4096 chars, no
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
fn ident(s: &str) -> bool {
    // Wave106: invisible/bidi lookalikes were distinct names.
    canonical(s)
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
fn clamp_int(x: i128, lo: i128, hi: i128, name: &str) -> Result<i128, OrganelleError> {
    if x < lo || x > hi {
        // Wave106: caller name was echoed at up to 4096 chars.
        return Err(err(format!("{}={x} outside [{lo},{hi}]", echo(name))));
    }
    Ok(x)
}
fn int128(v: &Value) -> Option<i128> {
    // Wave106: Python ints are arbitrary precision; u64 values beyond
    // i64 were rejected outright.
    v.as_i64()
        .map(i128::from)
        .or_else(|| v.as_u64().map(i128::from))
}
// Python json.dumps(sort_keys=True, default=str): separators (', ', ': '),
// ensure_ascii escapes, Python float repr.
fn py_json(v: &Value) -> String {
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
fn int_or(input: &Value, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => {
            let x = int128(v)
                .ok_or_else(|| err(format!("{key}: expected integer, got {}", shape(v))))?;
            clamp_int(x, lo as i128, hi as i128, key).map(|v| v as i64)
        }
    }
}
fn int_field(input: &Value, key: &str) -> Result<i128, OrganelleError> {
    let v = field(input, key)?;
    int128(v).ok_or_else(|| err(format!("{key}: expected integer, got {}", shape(v))))
}
fn validate_payload(payload: &Value) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(payload, 0)];
    let (mut seen, mut total_chars) = (1usize, 0usize);
    while let Some((v, depth)) = stack.pop() {
        if depth > 100 {
            return Err(err("payload nesting exceeds 100"));
        }
        match v {
            Value::String(s) => {
                total_chars += s.chars().count();
                if total_chars > 1_000_000 {
                    return Err(err("payload total string/key chars exceeds 1000000"));
                }
            }
            Value::Array(a) => {
                for x in a {
                    seen += 1;
                    if seen > 100_000 {
                        return Err(err("payload exceeds 100000 nodes"));
                    }
                    stack.push((x, depth + 1));
                }
            }
            Value::Object(o) => {
                for (k, x) in o {
                    total_chars += k.chars().count();
                    if total_chars > 1_000_000 {
                        return Err(err("payload total string/key chars exceeds 1000000"));
                    }
                    seen += 1;
                    if seen > 100_000 {
                        return Err(err("payload exceeds 100000 nodes"));
                    }
                    stack.push((x, depth + 1));
                }
            }
            _ => {}
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "constants" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({
            "MAX_TEXT_CHARS": 20000, "MAX_JSON_CHARS": 8000, "MAX_LABELS": 64,
            "MAX_SPANS": 256, "MAX_ARRAY_ELEMS": 2000000, "MAX_DB_ROWS": 1000,
            "MAX_HIDDEN": 512, "MAX_DIM": 1024, "MAX_GA_DIM": 32,
            "MAX_FLUID_SLOTS": 256, "MAX_SUBSTEPS": 512, "MAX_EVIDENCE_REFS": 32,
            "MAX_REF_CHARS": 256, "MAX_RATIONALE": 512}))
        }
        "clamp_int" => {
            check_fields(input, &["name", "x", "lo", "hi"])?;
            let name_v = field(input, "name")?;
            let name = name_v
                .as_str()
                .ok_or_else(|| err(format!("name: expected string, got {}", shape(name_v))))?;
            if !ident(name) {
                return Err(err(
                    "name: canonical identity required (non-blank unpadded string)",
                ));
            }
            let x = int_field(input, "x")?;
            let lo = int_field(input, "lo")?;
            let hi = int_field(input, "hi")?;
            if lo > hi {
                return Err(err("lo must be <= hi"));
            }
            let value = clamp_int(x, lo, hi, name)?;
            let value = if let Ok(v) = i64::try_from(value) {
                serde_json::json!(v)
            } else {
                serde_json::json!(u64::try_from(value).unwrap_or(0))
            };
            Ok(serde_json::json!({"value": value}))
        }
        "cap_text" => {
            check_fields(input, &["s", "limit"])?;
            let limit = int_or(input, "limit", MAX_TEXT_CHARS, 0, MAX_TEXT_CHARS)? as usize;
            let text: &str = match input.get("s") {
                None => return Err(err("s: missing required field")),
                Some(Value::Null) => "",
                Some(Value::String(s)) => s,
                Some(v) => {
                    return Err(err(format!("s: expected string or null, got {}", shape(v))))
                }
            };
            let nchars = text.chars().count();
            if nchars > 1_000_000 {
                return Err(err("s exceeds 1000000 chars"));
            }
            let truncated = nchars > limit;
            Ok(
                serde_json::json!({"text": text.chars().take(limit).collect::<String>(),
                "truncated": truncated}),
            )
        }
        "bounded_payload" => {
            check_fields(input, &["payload", "max_chars"])?;
            let mc = int_or(input, "max_chars", MAX_JSON_CHARS, 0, MAX_JSON_CHARS)? as usize;
            if input.get("payload").is_none() {
                return Err(err("payload: missing required field"));
            }
            validate_payload(&input["payload"])?;
            let falsy = input["payload"].is_null()
                || input["payload"] == serde_json::json!({})
                || input["payload"] == serde_json::json!([])
                || input["payload"] == Value::Bool(false)
                || input["payload"] == Value::String(String::new())
                // Wave106: Python `payload or {}` -- numeric zero is falsy.
                || input["payload"].as_f64() == Some(0.0);
            let raw = if falsy {
                "{}".to_string()
            } else {
                py_json(&input["payload"])
            };
            Ok(
                serde_json::json!({"text": raw.chars().take(mc).collect::<String>(),
                "truncated": raw.chars().count() > mc}),
            )
        }
        "array_budget" => {
            check_fields(input, &["sizes", "max_elems"])?;
            let max_elems = int_or(input, "max_elems", 2_000_000, 0, 2_000_000)?;
            let sizes_v = field(input, "sizes")?;
            let sizes = sizes_v
                .as_array()
                .ok_or_else(|| err(format!("sizes: expected array, got {}", shape(sizes_v))))?;
            if sizes.len() > 100_000 {
                return Err(err("sizes exceeds 100000"));
            }
            let mut total: i128 = 0;
            for (si, v) in sizes.iter().enumerate() {
                // Wave142: u64 sizes above i64::MAX were called
                // mistyped; they are real sizes over budget.
                let n = int128(v).filter(|n| *n >= 0).ok_or_else(|| {
                    err(format!(
                        "sizes[{si}]: expected non-negative integer, got {}",
                        shape(v)
                    ))
                })?;
                total += n;
            }
            if total > max_elems as i128 {
                return Err(err(format!("array budget exceeded: {total}>{max_elems}")));
            }
            Ok(serde_json::json!({"total": total as i64, "max_elems": max_elems, "ok": true}))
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
        name: "runtime-caps".to_string(),
        codon: "rc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference runtime caps organelle (ALGOS runtime_caps.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "constants".to_string(),
                description: "Cap constants".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "clamp_int".to_string(),
                description: "Validate int within [lo, hi]; canonical identity name".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","lo","hi","name"],"properties":{"name":{"type":"string","minLength":1,"maxLength":4096},"x":{"type":"integer"},"lo":{"type":"integer"},"hi":{"type":"integer"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "cap_text".to_string(),
                description: "Cap text length (codepoints), report truncation; s is string or null".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["s"],"properties":{"s":{"maxLength":1000000,"description":"string or null"},"limit":{"type":"integer","minimum":0,"maximum":20000,"default":20000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bounded_payload".to_string(),
                description: "Sorted-key JSON payload capped to max_chars; any JSON value; depth at most 100; 100000 nodes; falsy payload renders {}".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["payload"],"properties":{"payload":{"description":"any JSON value; depth at most 100; 100000 nodes; falsy payload renders {}"},"max_chars":{"type":"integer","minimum":0,"maximum":8000,"default":8000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "array_budget".to_string(),
                description: "Reject array sizes over budget; sizes are non-negative integers".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sizes"],"properties":{"sizes":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0}},"max_elems":{"type":"integer","minimum":0,"maximum":2000000,"default":2000000}}}),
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
