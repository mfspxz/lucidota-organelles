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
                } else if f == 0.0 {
                    if f.is_sign_negative() {
                        "-0.0".into()
                    } else {
                        "0.0".into()
                    }
                } else {
                    // Python repr(float): scientific iff exp < -4 or exp >= 16,
                    // exponent signed with >=2 digits (1e-05, 1e+16).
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
                    // Wave144: Python json.dumps uses short \b \f escapes.
                    '\u{8}' => out.push_str("\\b"),
                    '\u{c}' => out.push_str("\\f"),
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

fn bad_identity_char(c: char) -> bool {
    // Wave109: identity fields rejected control characters only, so
    // bidi/invisible lookalikes passed as python/model/blocker identities.
    c.is_control() || is_invisible(c)
}
fn exact(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 lose identity through f64 consumers.
    if let Some(u) = v.as_u64() {
        return (u <= 9_007_199_254_740_991).then_some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        return (i.unsigned_abs() <= 9_007_199_254_740_991).then_some(i as f64);
    }
    v.as_f64()
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let o = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn check_batch(v: &Value) -> Result<(), OrganelleError> {
    // Iterative budget for passthrough values: depth/nodes/total chars
    // (keys counted), decided on borrowed input before any clone/serialize.
    let mut stack = vec![(v, 0usize)];
    let mut nodes = 0usize;
    let mut total_chars = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if depth > 100 || nodes > 100_000 {
            return Err(err("value: nesting/node cap exceeded"));
        }
        match cur {
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => {
                for (k, x) in o {
                    total_chars = total_chars.saturating_add(k.chars().count());
                    stack.push((x, depth + 1));
                }
            }
            Value::String(s) => {
                total_chars = total_chars.saturating_add(s.chars().count());
            }
            _ => {}
        }
        if total_chars > 1_000_000 {
            return Err(err("value: total-char cap exceeded"));
        }
    }
    Ok(())
}
fn opt_str<'a>(input: &'a Value, key: &str, default: &'a str) -> Result<&'a str, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => {
            let t = v
                .as_str()
                .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
            // Wave109: a leading '-' is parsed as a delegate flag
            // (model="--execute"), embedded whitespace is not an
            // identity, bidi/invisible lookalikes passed.
            if !t.is_empty()
                && t.trim() == t
                && !t.starts_with('-')
                && !t.chars().any(|c| c.is_whitespace())
                && t.chars().count() <= 4096
                && !t.chars().any(bad_identity_char)
            {
                Ok(t)
            } else {
                Err(err(format!(
                    "{key} must be a canonical non-empty string <=4096 chars without control characters"
                )))
            }
        }
    }
}
fn opt_int(
    input: &Value,
    key: &str,
    default: i64,
    lo: i64,
    hi: i64,
) -> Result<i64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v.as_i64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| {
            err(format!(
                "{key} must be an integer in {lo}..={hi}, got {}",
                shape(v)
            ))
        }),
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "plan" => {
            check_fields(input, &["batches", "max_cloud_workers"])?;
            let maxw = opt_int(input, "max_cloud_workers", 24, 1, 100_000)?;
            let batches = field(input, "batches")?.as_array().ok_or_else(|| {
                err(format!(
                    "batches must be an array, got {}",
                    shape(&input["batches"])
                ))
            })?;
            if batches.len() > 100_000 {
                return Err(err("batches: <=100000 required"));
            }
            for (i, b) in batches.iter().enumerate() {
                if !b.is_object() {
                    return Err(err(format!(
                        "batches[{i}] must be an object, got {}",
                        shape(b)
                    )));
                }
            }
            check_batch(&input["batches"])?;
            let selected = (batches.len() as i64).min(maxw);
            Ok(serde_json::json!({"launch_count": batches.len(),
                "selected_workers": selected, "batches": batches}))
        }
        "command" => {
            check_fields(
                input,
                &["batch", "python", "model", "max_tokens", "execute"],
            )?;
            let python = opt_str(input, "python", "python3")?.to_string();
            let model = opt_str(input, "model", "llama-3.1-8b-instant")?.to_string();
            let max_tokens = opt_int(input, "max_tokens", 256, 1, 1_000_000)?;
            let execute = match input.get("execute") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err(format!("execute must be a boolean, got {}", shape(v))))?,
            };
            field(input, "batch")?;
            check_batch(&input["batch"])?;
            if !input["batch"].is_object() {
                return Err(err(format!(
                    "batch must be an object, got {}",
                    shape(&input["batch"])
                )));
            }
            let task = py_json_sorted_compact(&input["batch"]);
            let mut cmd = vec![
                python,
                "scripts/groq_goal_delegate.py".into(),
                "--kind".into(),
                "code-slice".into(),
                "--task".into(),
                task,
                "--model".into(),
                model,
                "--max-tokens".into(),
                max_tokens.to_string(),
                "--json".into(),
            ];
            if execute {
                cmd.push("--execute".into());
            }
            Ok(serde_json::json!({"cmd": cmd,
                "env_setdefault": {"GROQ_LOAD_DOTENV": "1"}}))
        }
        "parse_launch" => {
            check_fields(
                input,
                &[
                    "stdout",
                    "stderr",
                    "returncode",
                    "elapsed_ms",
                    "batch_size",
                    "subreceipt",
                ],
            )?;
            // Optionals first: mistyped stderr/returncode/elapsed_ms/
            // batch_size/subreceipt were masked by missing/malformed stdout.
            let stderr = match input.get("stderr") {
                None => "",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("stderr must be a string, got {}", shape(v))))?,
            };
            if stderr.chars().count() > 1_000_000 {
                return Err(err("stderr: <=1000000 chars required"));
            }
            let returncode = opt_int(input, "returncode", 124, -1_000_000, 1_000_000)?;
            if let Some(v) = input.get("elapsed_ms") {
                if exact(v)
                    .filter(|f| f.is_finite() && *f >= 0.0 && *f <= 9_007_199_254_740_991.0)
                    .is_none()
                {
                    return Err(err(format!(
                        "elapsed_ms must be a non-negative number within 2^53, got {}",
                        shape(v)
                    )));
                }
            }
            if let Some(v) = input.get("batch_size") {
                if v.as_i64()
                    .filter(|n| *n >= 0 && *n <= 9_007_199_254_740_991)
                    .is_none()
                {
                    return Err(err(format!(
                        "batch_size must be a non-negative integer within 2^53, got {}",
                        shape(v)
                    )));
                }
            }
            // Validate a present subreceipt even without REPORT_PATH;
            // mistyped values used to be silently dropped there. Budget
            // is decided on the borrowed value before cloning it out.
            let validated = match input.get("subreceipt") {
                None => None,
                Some(sr) => {
                    if !sr.is_object() {
                        return Err(err(format!(
                            "subreceipt must be an object, got {}",
                            shape(sr)
                        )));
                    }
                    check_batch(sr)?;
                    let mut bl: Vec<Value> = Vec::new();
                    if let Some(b) = sr.get("blockers") {
                        let arr = b.as_array().ok_or_else(|| {
                            err(format!("blockers must be an array, got {}", shape(b)))
                        })?;
                        if arr.len() > 100_000 {
                            return Err(err("blockers must be <=100000 entries"));
                        }
                        for (i, x) in arr.iter().enumerate() {
                            let s = x.as_str().ok_or_else(|| {
                                err(format!("blockers[{i}] must be a string, got {}", shape(x)))
                            })?;
                            if s.is_empty()
                                || s.trim() != s
                                || s.chars().count() > 4096
                                || s.chars().any(bad_identity_char)
                            {
                                return Err(err(
                                    "blockers must be non-blank unpadded strings <=4096 chars without control characters",
                                ));
                            }
                        }
                        bl.extend(arr.iter().cloned());
                    }
                    Some((sr.clone(), bl))
                }
            };
            let stdout = field(input, "stdout")?
                .as_str()
                .ok_or_else(|| {
                    err(format!(
                        "stdout must be a string, got {}",
                        shape(&input["stdout"])
                    ))
                })?
                .to_string();
            if stdout.chars().count() > 1_000_000 {
                return Err(err("stdout: <=1000000 chars required"));
            }
            let report_path = stdout
                .lines()
                .find(|l| l.starts_with("REPORT_PATH="))
                .map(|l| l.split_once('=').unwrap().1.trim().to_string())
                .unwrap_or_default();
            // Wave109: report_path was echoed unbounded, bidi/control intact.
            if report_path.chars().count() > 4096 || report_path.chars().any(bad_identity_char) {
                return Err(err(
                    "report_path must be <=4096 chars, no control/invisible/bidi characters",
                ));
            }
            let mut blockers: Vec<Value> = Vec::new();
            let mut subreceipt = serde_json::json!({});
            if !report_path.is_empty() {
                match validated {
                    Some((sr, bl)) => {
                        subreceipt = sr;
                        blockers = bl;
                    }
                    None => blockers.push(Value::String("subreceipt_parse_failed".into())),
                }
            }
            let tail = |s: &str| -> String {
                let chars: Vec<char> = s.chars().collect();
                chars[chars.len().saturating_sub(2000)..].iter().collect()
            };
            Ok(serde_json::json!({
                "returncode": returncode,
                "elapsed_ms": if input["elapsed_ms"].as_f64().map(|f| f == 0.0 && f.is_sign_negative()).unwrap_or(false) { serde_json::json!(0.0) } else { input["elapsed_ms"].clone() },
                "report_path": report_path, "subreceipt": subreceipt,
                "blockers": blockers,
                "stdout_tail": tail(&stdout), "stderr_tail": tail(stderr),
                "batch_size": input["batch_size"]}))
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
        name: "batch-launcher".to_string(), codon: "bl".to_string(),
        version: "1.0.0".to_string(), description: "Reference Groq batch launcher plan/command kernel (scripts/groq_batch_launcher.py port)".to_string(),
        contracts: vec![Contract { op: "plan".to_string(), description: "plan_launches worker selection; batch values depth at most 100, 100000 nodes, 1000000 total chars".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["batches"],"properties":{"batches":{"type":"array","maxItems":100000,"items":{"type":"object"}},"max_cloud_workers":{"type":"integer","minimum":1,"maximum":100000,"default":24}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "command".to_string(), description: "Delegate subprocess command for one batch; canonical python/model identity, no leading '-', batch depth at most 100, 100000 nodes, 1000000 total chars".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["batch"],"properties":{"batch":{"type":"object"},"python":{"type":"string","minLength":1,"maxLength":4096,"default":"python3"},"model":{"type":"string","minLength":1,"maxLength":4096,"default":"llama-3.1-8b-instant"},"max_tokens":{"type":"integer","minimum":1,"maximum":1000000,"default":256},"execute":{"type":"boolean","default":false}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "parse_launch".to_string(), description: "Parse delegate stdout into launch record; canonical blockers, canonical report_path, elapsed_ms/batch_size within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["stdout"],"properties":{"stdout":{"type":"string","maxLength":1000000},"stderr":{"type":"string","maxLength":1000000},"returncode":{"type":"integer","minimum":-1000000,"maximum":1000000,"default":124},"elapsed_ms":{"type":"number","minimum":0,"maximum":9007199254740991u64},"batch_size":{"type":"integer","minimum":0,"maximum":9007199254740991u64},"subreceipt":{"type":"object"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
