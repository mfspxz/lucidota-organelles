//! ref-eventd-kernels (codon `ek`) — port of eventd/src/main.rs (A56-A58)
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

/// Wave106: bounded/masked error echo.
/// Wave145: extended invisible set (variation selectors incl.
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
/// Wave145: name the actual JSON shape; missing vs null vs mistyped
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
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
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
    let v = field(input, key)?;
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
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
fn str_list_named(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("string array capped at 100000"));
    }
    // Wave106: total text budget on borrowed strings before cloning.
    let mut budget = 10_000_000usize;
    for x in a {
        if let Some(s) = x.as_str() {
            budget = budget
                .checked_sub(s.len())
                .ok_or_else(|| err("string array total text budget exceeded"))?;
        }
    }
    let _ = budget;
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{name}[{i}] must be a string, got {}", shape(x))))
        })
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    str_list_named(v, "value")
}
fn ident_ok(s: &str) -> bool {
    // Wave106: invisible/bidi lookalikes were distinct identities.
    s.chars().count() <= 4096 && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn opt_u64(input: &Value, key: &str, default: u64) -> Result<u64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        // Wave145: integers beyond 2^53 silently rounded for consumers.
        Some(v) => v
            .as_u64()
            .filter(|n| *n <= 9_007_199_254_740_992)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be a non-negative integer within 2^53, got {}",
                    shape(v)
                ))
            }),
    }
}
fn opt_str<'a>(input: &'a Value, key: &str, default: &'a str) -> Result<&'a str, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_str()
            .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v)))),
    }
}
fn opt_bool(input: &Value, key: &str, default: bool) -> Result<bool, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "debounce_sim" => {
            check_fields(input, &["events_ms", "debounce_secs"])?;
            // file_watch_task discrete model: event sets pending (unless in
            // post-fire cooldown); 1s tick then debounce sleep, drain,
            // fire, cooldown = fire + debounce. debounce floored at 2s.
            let debounce_secs = opt_u64(input, "debounce_secs", 10)?.max(2);
            let debounce_ms = i64::try_from(debounce_secs)
                .ok()
                .and_then(|d| d.checked_mul(1000))
                .ok_or_else(|| err("debounce_secs too large"))?;
            let events_arr = field(input, "events_ms")?.as_array().ok_or_else(|| {
                err(format!(
                    "events_ms must be an array, got {}",
                    shape(&input["events_ms"])
                ))
            })?;
            if events_arr.len() > 100_000 {
                return Err(err("events_ms exceeds 100000 entries"));
            }
            let mut events: Vec<i64> = events_arr
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_i64()
                        .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_992)
                        .ok_or_else(|| {
                            err(format!(
                                "events_ms[{i}] must be an integer within 2^53, got {}",
                                shape(v)
                            ))
                        })
                })
                .collect::<Result<_, OrganelleError>>()?;
            events.sort();
            let mut fires: Vec<i64> = Vec::new();
            let mut cooldown_until = i64::MIN;
            let mut i = 0;
            while i < events.len() {
                if events[i] < cooldown_until {
                    i += 1;
                    continue;
                }
                let fire = events[i]
                    .checked_add(1000)
                    .and_then(|f| f.checked_add(debounce_ms))
                    .ok_or_else(|| err("event time overflow"))?;
                fires.push(fire);
                cooldown_until = fire
                    .checked_add(debounce_ms)
                    .ok_or_else(|| err("event time overflow"))?;
                while i < events.len() && events[i] <= fire {
                    i += 1;
                }
            }
            Ok(serde_json::json!({"fires_ms": fires,
                "debounce_ms": debounce_ms}))
        }
        "ledger_chunk" => {
            check_fields(input, &["data", "offset", "pattern", "path"])?;
            // ledger_task chunk: complete lines only, pattern substring,
            // source_key ledger:{path}:{line_off}. Faithful quirk: empty
            // and pattern-mismatch lines do NOT advance line_off.
            let mut off = usize::try_from(opt_u64(input, "offset", 0)?)
                .map_err(|_| err("offset too large"))?;
            let pattern = opt_str(input, "pattern", "")?;
            let path = opt_str(input, "path", "")?;
            if !ident_ok(pattern) || !ident_ok(path) {
                return Err(err("pattern/path must be <=4096 chars, no control"));
            }
            let data = text_of(input, "data")?;
            if data.chars().count() > 1_000_000 {
                return Err(err("data too large"));
            }
            let len = data.len();
            let mut rotated = false;
            if len < off {
                off = 0;
                rotated = true;
            }
            let mut fired = Vec::new();
            let mut new_off = off;
            if len > off {
                if !data.is_char_boundary(off) {
                    return Err(err("offset is not a char boundary"));
                }
                let chunk = &data[off..len];
                let mut lines: Vec<&str> = chunk.split('\n').collect();
                let partial = if chunk.ends_with('\n') {
                    ""
                } else {
                    lines.pop().unwrap_or("")
                };
                let consumed = len - partial.len();
                let mut line_off = off as u64;
                for line in lines {
                    if line.is_empty() {
                        continue;
                    }
                    if !pattern.is_empty() && !line.contains(pattern) {
                        continue;
                    }
                    let head: String = line.chars().take(500).collect();
                    fired.push(serde_json::json!({"line": line, "head": head,
                        "source_key": format!("ledger:{path}:{line_off}")}));
                    line_off += (line.len() + 1) as u64;
                }
                new_off = consumed;
            }
            Ok(serde_json::json!({"fired": fired, "new_offset": new_off,
                "rotated": rotated}))
        }
        "interval_decision" => {
            check_fields(
                input,
                &[
                    "code",
                    "fire_on_exit",
                    "on_change_only",
                    "output",
                    "prev_hash",
                    "emit_kind",
                ],
            )?;
            let code = match input.get("code") {
                None => 0,
                Some(v) => v
                    .as_i64()
                    .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_992)
                    .ok_or_else(|| {
                        err(format!(
                            "code must be an integer within 2^53, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let fire_on_exit: Vec<i64> = match input.get("fire_on_exit") {
                None => Vec::new(),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("fire_on_exit must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 100_000 {
                        return Err(err("fire_on_exit exceeds 100000 entries"));
                    }
                    a.iter()
                        .enumerate()
                        .map(|(i, x)| {
                            x.as_i64()
                                .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_992)
                                .ok_or_else(|| {
                                    err(format!(
                                        "fire_on_exit[{i}] must be an integer within 2^53, got {}",
                                        shape(x)
                                    ))
                                })
                        })
                        .collect::<Result<_, OrganelleError>>()?
                }
            };
            if fire_on_exit
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != fire_on_exit.len()
            {
                return Err(err("fire_on_exit must be unique"));
            }
            if input.get("prev_hash").is_some() {
                let prev = opt_str(input, "prev_hash", "")?;
                if !ident_ok(prev) {
                    return Err(err("prev_hash must be <=4096 chars, no control"));
                }
            }
            let on_change = opt_bool(input, "on_change_only", false)?;
            let emit_kind = opt_str(input, "emit_kind", "watch.fired")?;
            if emit_kind.trim().is_empty() || emit_kind.trim() != emit_kind || !ident_ok(emit_kind)
            {
                return Err(err("emit_kind must be non-blank"));
            }
            let output = text_of(input, "output")?;
            if output.chars().count() > 1_000_000 {
                return Err(err("output too large"));
            }
            let hash = sha256_hex(output.as_bytes());
            let mut fire = fire_on_exit.contains(&code);
            let mut hash_written = false;
            if on_change {
                let prev = opt_str(input, "prev_hash", "")?;
                if prev.trim() != hash {
                    hash_written = true;
                    fire = true;
                }
            } else if fire_on_exit.is_empty() {
                fire = true;
            }
            if code != 0 && !fire_on_exit.contains(&code) && !on_change {
                fire = true;
            }
            let kind = if code != 0 && !fire_on_exit.contains(&code) {
                "watch.error"
            } else {
                emit_kind
            };
            Ok(serde_json::json!({"fire": fire, "kind": kind, "hash": hash,
                "hash_written": hash_written}))
        }
        "ignore_filter" => {
            check_fields(input, &["paths", "ignore_dirs"])?;
            let ignore = str_list_named(field(input, "ignore_dirs")?, "ignore_dirs")?;
            if ignore.len() > 100_000
                || ignore
                    .iter()
                    .any(|d| d.trim().is_empty() || d.trim() != d || !ident_ok(d))
                || ignore
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != ignore.len()
                // Wave145: an entry with '/' can never match a path
                // component and silently ignored nothing.
                || ignore.iter().any(|d| d.contains('/'))
            {
                return Err(err(
                    "ignore_dirs entries must be non-blank unpadded unique without slash",
                ));
            }
            let paths = str_list_named(field(input, "paths")?, "paths")?;
            if paths.len() > 100_000
                || paths
                    .iter()
                    .any(|p| p.trim().is_empty() || p.trim() != p || !ident_ok(p))
            {
                return Err(err("paths entries must be non-blank unpadded"));
            }
            let ignore_set: std::collections::HashSet<&str> =
                ignore.iter().map(String::as_str).collect();
            let skip = paths
                .iter()
                .any(|p| p.split('/').any(|c| ignore_set.contains(c)));
            Ok(serde_json::json!({"skip": skip}))
        }
        "effective" => {
            check_fields(input, &["debounce_secs", "every_secs"])?;
            Ok(serde_json::json!({
            "debounce_secs": opt_u64(input, "debounce_secs", 10)?.max(2),
            "every_secs": opt_u64(input, "every_secs", 0)?.max(30),
            "ledger_poll_secs": 5}))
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
        name: "eventd-kernels".to_string(), codon: "ek".to_string(),
        version: "1.0.0".to_string(), description: "Reference eventd watch kernels: debounce, ledger tail, interval change (eventd/src/main.rs port)".to_string(),
        contracts: vec![Contract { op: "debounce_sim".to_string(), description: "Quiet-period debounce + cooldown simulation; handler-enforced: debounce floored at 2, integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","required":["events_ms"],"additionalProperties":false,"properties":{"events_ms":{"type":"array","maxItems":100000,"items":{"type":"integer"}},"debounce_secs":{"type":"integer","minimum":0,"default":10}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "ledger_chunk".to_string(), description: "Byte-offset ledger tail chunk processing; handler-enforced: canonical pattern/path identity, integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","required":["data"],"additionalProperties":false,"properties":{"data":{"type":"string","maxLength":1000000},"offset":{"type":"integer","minimum":0,"default":0},"pattern":{"type":"string","maxLength":4096,"default":""},"path":{"type":"string","maxLength":4096,"default":""}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "interval_decision".to_string(), description: "Interval fire decision incl. change hash; handler-enforced: unique fire_on_exit, canonical emit_kind identity, integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","required":["output"],"additionalProperties":false,"properties":{"code":{"type":"integer","default":0},"fire_on_exit":{"type":"array","maxItems":100000,"items":{"type":"integer"}},"on_change_only":{"type":"boolean","default":false},"output":{"type":"string","maxLength":1000000},"prev_hash":{"type":"string","maxLength":4096},"emit_kind":{"type":"string","minLength":1,"maxLength":4096,"default":"watch.fired"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "ignore_filter".to_string(), description: "Ignore-dir path filter; handler-enforced: canonical unique ignore_dirs, ignore_dirs entries contain no slash, canonical paths".to_string(), input_schema: serde_json::json!({"type":"object","required":["paths","ignore_dirs"],"additionalProperties":false,"properties":{"paths":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"ignore_dirs":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "effective".to_string(), description: "Debounce/interval floors; handler-enforced: debounce floored at 2, every_secs floored at 30, integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{"debounce_secs":{"type":"integer","minimum":0,"default":10},"every_secs":{"type":"integer","minimum":0,"default":0}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
