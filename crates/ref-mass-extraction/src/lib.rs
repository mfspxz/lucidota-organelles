//! ref-mass-extraction (codon `mx`) — port of remote-migrations/diogenes/scripts/groq_mass_extraction.py (A75) (batch10 lane AB). ReadOnly, Proven.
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

/// Wave151: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave151: name the actual JSON shape; missing vs null vs mistyped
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}

fn invisible(c: char) -> bool {
    is_invisible(c)
}

fn clean_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s
}

fn identity_ok(s: &str) -> bool {
    clean_str(s) && s.chars().count() <= 4096 && !s.chars().any(invisible)
}
fn check_passthrough(v: &Value, what: &str) -> Result<(), OrganelleError> {
    // Borrowed iterative walk: total key+string chars, depth, node count.
    let mut stack = vec![(v, 0usize)];
    let (mut chars, mut nodes) = (0usize, 0usize);
    while let Some((x, d)) = stack.pop() {
        if d > 100 {
            return Err(err(format!("{what} nesting exceeds 100")));
        }
        nodes += 1;
        if nodes > 100_000 {
            return Err(err(format!("{what} exceeds 100000 nodes")));
        }
        match x {
            Value::String(s) => chars += s.chars().count(),
            Value::Array(a) => stack.extend(a.iter().map(|y| (y, d + 1))),
            Value::Object(o) => {
                for (k, y) in o {
                    chars += k.chars().count();
                    stack.push((y, d + 1));
                }
            }
            _ => {}
        }
        if chars > 1_000_000 {
            return Err(err(format!("{what} exceeds 1000000 total chars")));
        }
    }
    Ok(())
}
fn check_str_array(v: &Value, key: &str) -> Result<(), OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be a string array")))?;
    if a.len() > 100_000 {
        return Err(err(format!("{key} exceeds 100000 entries")));
    }
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    for (i, x) in a.iter().enumerate() {
        let s = x.as_str().filter(|s| identity_ok(s)).ok_or_else(|| {
            err(format!(
                "{key}[{i}] must be a non-blank unpadded string, got {}",
                shape(x)
            ))
        })?;
        total += s.chars().count();
        if total > 1_000_000 {
            return Err(err(format!("{key} exceeds 1000000 total chars")));
        }
        if !seen.insert(s) {
            return Err(err(format!("{key} must be unique")));
        }
    }
    Ok(())
}
/// Wave151: duplicate keys in extracted JSON silently last-won.
fn strict_parse(text: &str) -> Option<Value> {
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
                        if out.insert(k, v).is_some() {
                            return Err(serde::de::Error::custom("duplicate JSON object key"));
                        }
                    }
                    Ok(StrictValue(Value::Object(out)))
                }
            }
            deserializer.deserialize_any(V)
        }
    }
    serde_json::from_str::<StrictValue>(text)
        .ok()
        .map(|StrictValue(v)| v)
}
fn extract_json(text: &str) -> Option<Value> {
    let mut cleaned = text.trim().to_string();
    if cleaned.starts_with("```") {
        if let Some(i) = cleaned.find('\n') {
            cleaned = cleaned[i + 1..].to_string();
        }
    }
    if cleaned.trim_end().ends_with("```") {
        let t = cleaned.trim_end();
        cleaned = t[..t.len() - 3].to_string();
    }
    let start = cleaned.find('{')?;
    let cleaned = &cleaned[start..];
    if let Some(v) = strict_parse(cleaned) {
        return Some(v);
    }
    if let Some(last) = cleaned.rfind('}') {
        if last > 0 {
            if let Some(v) = strict_parse(&cleaned[..last + 1]) {
                return Some(v);
            }
        }
    }
    // Scan every '{' start: an invalid brace block before the real
    // object hid it (the old single depth walk never restarted).
    for (start, c) in cleaned.char_indices() {
        if c != '{' {
            continue;
        }
        let (mut depth, mut in_str, mut esc) = (0i32, false, false);
        for (i, c) in cleaned[start..].char_indices() {
            if esc {
                esc = false;
                continue;
            }
            if c == '\\' && in_str {
                esc = true;
                continue;
            }
            if c == '"' {
                in_str = !in_str;
                continue;
            }
            if in_str {
                continue;
            }
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if depth == 0 {
                    if let Some(v) = strict_parse(&cleaned[start..start + i + 1]) {
                        return Some(v);
                    }
                    break;
                }
            }
        }
    }
    None
}
fn wrapped_records(p: &Value) -> Option<Vec<Value>> {
    for k in [
        "extracted_pairs",
        "labels",
        "pairs",
        "records",
        "items",
        "data",
    ] {
        if let Some(a) = p[k].as_array() {
            return Some(a.clone());
        }
    }
    None
}
// Python json.dumps(v, sort_keys=True) with default separators and
// ensure_ascii=True, so _hash_label matches the upstream hash input.
fn py_json(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '\u{8}' => out.push_str("\\b"),
                    '\u{c}' => out.push_str("\\f"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c if (c as u32) < 0x7f => out.push(c),
                    c if (c as u32) <= 0xffff => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c => {
                        let n = c as u32 - 0x10000;
                        out.push_str(&format!(
                            "\\u{:04x}\\u{:04x}",
                            0xd800 + (n >> 10),
                            0xdc00 + (n & 0x3ff)
                        ));
                    }
                }
            }
            out.push('"');
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(py_json).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!(
                        "{}: {}",
                        py_json(&Value::String((*k).clone())),
                        py_json(&o[*k])
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))
}
fn req_nonempty(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let s = text_of(input, key)?;
    if !identity_ok(&s) {
        return Err(err(format!("{key} must be non-empty")));
    }
    Ok(s)
}

fn grapheme_take(s: &str, n: usize) -> String {
    // Char truncation split combining sequences / ZWJ emoji / flags.
    let mut out = String::new();
    let mut clusters = 0usize;
    let mut prev_zwj = false;
    let mut ri_run = 0usize;
    for c in s.chars() {
        let cp = c as u32;
        let extend = matches!(cp, 0x300..=0x36f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff
            | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f
            | 0x1f3fb..=0x1f3ff | 0xe0100..=0xe01ef)
            || c == '\u{200d}';
        let ri = (0x1f1e6..=0x1f1ff).contains(&cp);
        let joins = extend || prev_zwj || (ri && ri_run % 2 == 1);
        if !joins {
            if clusters == n {
                break;
            }
            clusters += 1;
        }
        out.push(c);
        prev_zwj = c == '\u{200d}';
        ri_run = if ri { ri_run + 1 } else { 0 };
    }
    out
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "extract_json" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            if text.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            Ok(serde_json::json!({"object":extract_json(&text)}))
        }
        "extract_jsonl" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            if text.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            let mut results = Vec::new();
            for line in text.trim().lines() {
                let l = line.trim();
                if l.starts_with('{') {
                    if let Some(v) = strict_parse(l) {
                        results.push(v);
                    }
                }
            }
            if results.len() == 1 {
                if let Some(a) = wrapped_records(&results[0]) {
                    results = a;
                }
            }
            if results.is_empty() {
                if let Some(v) = strict_parse(text.trim()) {
                    if let Some(a) = v.as_array() {
                        results = a.clone();
                    } else if let Some(a) = wrapped_records(&v) {
                        results = a;
                    } else if v.is_object() {
                        results = vec![v];
                    }
                }
                if results.is_empty() {
                    if let Some(p) = extract_json(&text) {
                        if let Some(a) = wrapped_records(&p) {
                            results = a;
                        } else {
                            results = vec![p];
                        }
                    }
                }
            }
            if results.len() > 100_000 {
                return Err(err("records exceeds 100000"));
            }
            Ok(serde_json::json!({"records":results}))
        }
        "chunk_records" => {
            check_fields(input, &["records", "chunk_size"])?;
            // chunk_size first; borrowed records, caps before cloning.
            let size_v = field(input, "chunk_size")?;
            let size = size_v.as_u64().filter(|n| *n >= 1).ok_or_else(|| {
                err(format!(
                    "chunk_size must be a positive integer, got {}",
                    shape(size_v)
                ))
            })? as usize;
            let recs = req_array(input, "records")?;
            if recs.len() > 100_000 {
                return Err(err("records exceeds 100000"));
            }
            for r in recs {
                check_passthrough(r, "record")?;
            }
            let chunks: Vec<Value> = recs
                .chunks(size)
                .map(|c| Value::Array(c.to_vec()))
                .collect();
            Ok(serde_json::json!({"chunks":chunks}))
        }
        "merge_labels" => {
            check_fields(
                input,
                &["records", "labels", "source_file", "source_sha", "now"],
            )?;
            // Source/now scalars first; borrowed records/labels after.
            req_nonempty(input, "source_file")?;
            req_nonempty(input, "source_sha")?;
            let now = match input.get("now") {
                None => "".to_string(),
                Some(v) => v
                    .as_str()
                    .filter(|s| s.is_empty() || identity_ok(s))
                    .map(String::from)
                    .ok_or_else(|| err("now must be a non-blank unpadded string"))?,
            };
            let records = req_array(input, "records")?;
            let labels = req_array(input, "labels")?;
            if records.len() > 100_000 || labels.len() > 100_000 {
                return Err(err("records/labels exceeds 100000"));
            }
            let mut map = std::collections::HashMap::new();
            for (li, lb) in labels.iter().enumerate() {
                if !lb.is_object() {
                    return Err(err(format!(
                        "labels[{li}] must be an object, got {}",
                        shape(lb)
                    )));
                }
                // Trim-normalization pinned by wave83 guard.
                let rid = lb["id"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| identity_ok(s))
                    .ok_or_else(|| err("label id must be a non-empty string"))?;
                check_passthrough(lb, "label")?;
                if let Some(v) = lb.get("content_type") {
                    if v.as_str().is_none_or(|s| !identity_ok(s)) {
                        return Err(err("content_type must be a non-blank unpadded string"));
                    }
                }
                if let Some(v) = lb.get("reasoning_patterns") {
                    check_str_array(v, "reasoning_patterns")?;
                }
                if let Some(v) = lb.get("claim_codes") {
                    check_str_array(v, "claim_codes")?;
                }
                if let Some(v) = lb.get("outcome") {
                    if v.as_str().is_none_or(|s| !identity_ok(s)) {
                        return Err(err("outcome must be a non-blank unpadded string"));
                    }
                }
                if let Some(v) = lb.get("quality_score") {
                    let q = v
                        .as_f64()
                        .filter(|q| q.is_finite() && (0.0..=1.0).contains(q))
                        .ok_or_else(|| err("quality_score must be a number in [0, 1]"))?;
                    let _ = q;
                }
                if let Some(v) = lb.get("created_at") {
                    if v.as_str().is_none_or(|s| !identity_ok(s)) {
                        return Err(err("created_at must be a non-blank unpadded string"));
                    }
                }
                if map.insert(rid.clone(), lb).is_some() {
                    return Err(err("duplicate label id"));
                }
            }
            let mut pairs = Vec::new();
            let mut seen_rids = std::collections::HashSet::new();
            for (idx, rec) in records.iter().enumerate() {
                if !rec.is_object() {
                    return Err(err(format!(
                        "records[{idx}] must be an object, got {}",
                        shape(rec)
                    )));
                }
                check_passthrough(rec, "record")?;
                if let Some(v) = rec.get("claim_codes") {
                    check_str_array(v, "claim_codes")?;
                }
                if let Some(v) = rec.get("outcome") {
                    if v.as_str().is_none_or(|s| !identity_ok(s)) {
                        return Err(err("outcome must be a non-blank unpadded string"));
                    }
                }
                for k in ["full_text", "text", "full"] {
                    if let Some(v) = rec.get(k) {
                        if !v.is_string() {
                            return Err(err(format!("{k} must be a string")));
                        }
                    }
                }
                if let Some(v) = rec.get("sections") {
                    let so = v
                        .as_object()
                        .ok_or_else(|| err("sections must be an object"))?;
                    for k in ["issues", "conclusion"] {
                        if let Some(x) = so.get(k) {
                            if !x.is_string() {
                                return Err(err(format!("sections.{k} must be a string")));
                            }
                        }
                    }
                }
                let rid = match &rec["id"] {
                    Value::String(s) if identity_ok(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => {
                        return Err(err(
                            "record id must be a non-blank unpadded string or number",
                        ))
                    }
                };
                if !seen_rids.insert(rid.clone()) {
                    return Err(err("duplicate record id"));
                }
                let null = Value::Null;
                let lb: &Value = map
                    .get(&rid)
                    .copied()
                    .or_else(|| map.get(&format!("r{}", idx + 1)).copied())
                    .or_else(|| map.get(&idx.to_string()).copied())
                    .or_else(|| labels.get(idx))
                    .unwrap_or(&null);
                let mut messages = match rec.get("messages") {
                    None => Vec::new(),
                    Some(v) => {
                        let a = v
                            .as_array()
                            .ok_or_else(|| err("messages must be an array of objects"))?;
                        if a.iter().any(|m| {
                            !m.is_object()
                                || m["role"].as_str().is_none_or(|s| !clean_str(s))
                                || !m["content"].is_string()
                        }) {
                            return Err(err(
                                "messages must be objects with role and content strings",
                            ));
                        }
                        a.clone()
                    }
                };
                if messages.is_empty() {
                    let mut text = "";
                    for k in ["full_text", "text", "full"] {
                        if let Some(v) = rec.get(k) {
                            let t = v
                                .as_str()
                                .ok_or_else(|| err(format!("{k} must be a string")))?;
                            if !t.is_empty() {
                                text = t;
                                break;
                            }
                        }
                    }
                    if !text.is_empty() {
                        let sections = match rec.get("sections") {
                            None => Value::Null,
                            Some(v) if v.is_object() => v.clone(),
                            Some(_) => return Err(err("sections must be an object")),
                        };
                        let issues = match sections.get("issues") {
                            None => "",
                            Some(v) => v
                                .as_str()
                                .ok_or_else(|| err("sections.issues must be a string"))?,
                        };
                        let concl = match sections.get("conclusion") {
                            None => "",
                            Some(v) => v
                                .as_str()
                                .ok_or_else(|| err("sections.conclusion must be a string"))?,
                        };
                        let truncated: String = grapheme_take(text, 2000);
                        messages = vec![
                            serde_json::json!({"role":"user","content":if issues.is_empty(){"Analyze this case"}else{issues}}),
                            serde_json::json!({"role":"assistant","content":if concl.is_empty(){truncated.as_str()}else{concl}}),
                        ];
                    }
                }
                let hash_label = if lb.is_null() {
                    String::new()
                } else {
                    sha256_hex(py_json(lb).as_bytes())
                };
                pairs.push(serde_json::json!({"id":rid,"source":input["source_file"],
    "content_type":lb["content_type"].as_str().unwrap_or("unknown"),
    "reasoning_patterns":lb.get("reasoning_patterns").cloned().unwrap_or(serde_json::json!([])),
    "claim_codes":rec.get("claim_codes").cloned().unwrap_or_else(||lb.get("claim_codes").cloned().unwrap_or(serde_json::json!([]))),
    "outcome":rec.get("outcome").cloned().unwrap_or_else(||lb.get("outcome").cloned().unwrap_or(serde_json::json!("UNKNOWN"))),
    "quality_score":match lb.get("quality_score") {
        Some(v) if v.as_f64() == Some(0.0) && v.as_f64().is_some_and(|q| q.is_sign_negative()) =>
            serde_json::json!(0.0),
        Some(v) => v.clone(), None => serde_json::json!(0.5) },
    "training_pair":{"messages":messages.into_iter().take(4).collect::<Vec<_>>()},
    "_source_sha256":input["source_sha"],"_hash_label":hash_label,
    "created_at":lb["created_at"].as_str().unwrap_or(&now),
    "processed_at":now,"verified_at":now}));
            }
            Ok(serde_json::json!({"pairs":pairs}))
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
        name: "mass-extraction".to_string(),
        codon: "mx".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq mass extraction JSON merge kernels (A75 port)".to_string(),
        contracts: vec![
            Contract {
                op: "extract_json".to_string(),
                description: "Extract JSON object from fenced/truncated text; text <=1000000 chars; duplicate object keys rejected; chunk_size integer >= 1; ids non-blank unpadded <=4096 no invisible/control".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "extract_jsonl".to_string(),
                description: "Extract JSONL objects or wrapped list".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "chunk_records".to_string(),
                description: "Chunk records".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["records", "chunk_size"],"properties":{"records":{"type":"array","items":{"type":"object"},"maxItems":100000},"chunk_size":{"type":"integer","minimum":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "merge_labels".to_string(),
                description: "Merge labels with source records (timestamps caller-supplied)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["records", "labels", "source_file", "source_sha"],"properties":{"records":{"type":"array","items":{"type":"object"},"maxItems":100000},"labels":{"type":"array","items":{"type":"object"},"maxItems":100000},"source_file":{"type":"string","minLength":1,"maxLength":4096},"source_sha":{"type":"string","minLength":1,"maxLength":4096},"now":{"type":"string","maxLength":4096}}}),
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
