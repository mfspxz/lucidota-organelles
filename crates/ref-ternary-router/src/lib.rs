//! ref-ternary-router (codon `tu`) — exact port of
//! remote-migrations/diogenes/ALGOS/ternary_router.py
//! (batch8 lane Z). ReadOnly, Proven.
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

/// Wave148: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the Wave109 set leaked these through error echoes
/// and identity checks; echo truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bad_identity_char(c: char) -> bool {
    c.is_control() || is_invisible(c)
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if bad_identity_char(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave148: name the actual JSON shape; missing vs null vs mistyped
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

/// Strict JSON value: duplicate object keys are an error instead of
/// silently keeping the last value (Wave109 parse_context).
struct StrictValue(Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Bool(v)))
            }
            fn visit_i64<E>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v.to_string())))
            }
            fn visit_string<E>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v)))
            }
            fn visit_unit<E>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<StrictValue>()? {
                    out.push(v.0);
                }
                Ok(StrictValue(Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, v)) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v.0).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate key {}",
                            echo(&k)
                        )));
                    }
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], label: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{label} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("{label}: unknown field {}", echo(k))));
        }
    }
    Ok(())
}
/// Wave148: required object field with missing vs null vs mistyped
/// distinct (was one generic "object required").
fn object_field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key}: missing required field"))),
        Some(v) if v.is_object() => Ok(v),
        Some(v) => Err(err(format!("{key} must be an object, got {}", shape(v)))),
    }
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
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn packet_fields(packet: &Value) -> Result<(String, String, Value), OrganelleError> {
    check_fields_named(
        packet,
        &[
            "text_surface",
            "raw_command",
            "text",
            "normalized_intent",
            "intent",
            "source",
            "source_ref",
            "epistemic_flag",
            "ontology_terms",
            "payload",
        ],
        "packet",
    )?;
    for k in [
        "text_surface",
        "raw_command",
        "text",
        "normalized_intent",
        "intent",
        "source",
        "source_ref",
        "epistemic_flag",
    ] {
        if let Some(s) = packet.get(k).and_then(|v| v.as_str()) {
            if s.chars().count() > 1_000_000 {
                return Err(err(format!("packet.{k} too large")));
            }
            // Identity fields: padded/whitespace-only distinct from clean.
            if [
                "normalized_intent",
                "intent",
                "source",
                "source_ref",
                "epistemic_flag",
            ]
            .contains(&k)
                && !s.is_empty()
                && (s.trim() != s || s.chars().count() > 4096 || s.chars().any(bad_identity_char))
            {
                return Err(err(format!(
                    "packet.{k} must be unpadded, <=4096 chars, no control/invisible characters"
                )));
            }
        }
    }
    // Present-but-malformed fields were silently skipped/defaulted.
    for k in [
        "text_surface",
        "raw_command",
        "text",
        "normalized_intent",
        "intent",
        "source",
        "source_ref",
        "epistemic_flag",
    ] {
        if let Some(v) = packet.get(k) {
            if !v.is_null() && !v.is_string() {
                return Err(err(format!(
                    "packet.{k} must be a string, got {}",
                    shape(v)
                )));
            }
        }
    }
    if let Some(v) = packet.get("ontology_terms") {
        if !v.is_null() {
            let terms = v.as_array().ok_or_else(|| {
                err(format!(
                    "packet.ontology_terms must be an array, got {}",
                    shape(v)
                ))
            })?;
            if terms.len() > 100_000 {
                return Err(err("packet.ontology_terms too large"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut total_chars = 0usize;
            for (i, t) in terms.iter().enumerate() {
                let t = t.as_str().ok_or_else(|| {
                    err(format!(
                        "packet.ontology_terms[{i}] must be a string, got {}",
                        shape(t)
                    ))
                })?;
                if t.trim().is_empty()
                    || t.trim() != t
                    || t.chars().count() > 4096
                    || t.chars().any(bad_identity_char)
                {
                    return Err(err(format!(
                        "packet.ontology_terms[{i}] must be non-blank unpadded, <=4096 chars, no control/invisible characters"
                    )));
                }
                // Wave109: per-term cap but no total; terms are cloned
                // into backend_context (300 x 4096 chars passed).
                total_chars += t.chars().count();
                if total_chars > 1_000_000 {
                    return Err(err("ontology_terms total chars exceeds 1000000"));
                }
                if !seen.insert(t) {
                    return Err(err(format!(
                        "packet.ontology_terms[{i}] duplicate term {}",
                        echo(t)
                    )));
                }
            }
        }
    }
    if let Some(v) = packet.get("payload") {
        if !v.is_null() && !v.is_object() {
            return Err(err(format!(
                "packet.payload must be an object, got {}",
                shape(v)
            )));
        }
    }
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| packet[*k].as_str().filter(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string()
    };
    let text = pick(&["text_surface", "raw_command", "text"]);
    let intent = {
        let i = pick(&["normalized_intent", "intent"]);
        if i.is_empty() {
            "bytewax_rete_bandit".to_string()
        } else {
            i
        }
    };
    let context = serde_json::json!({
        "source": packet.get("source").cloned().unwrap_or(Value::Null),
        "source_ref": packet.get("source_ref").cloned().unwrap_or(Value::Null),
        "ontology_terms": if packet["ontology_terms"].is_null()
            { serde_json::json!([]) } else { packet["ontology_terms"].clone() },
        "epistemic_flag": packet.get("epistemic_flag").cloned().unwrap_or(Value::Null),
        "payload": if packet["payload"].is_null()
            { serde_json::json!({}) } else { packet["payload"].clone() },
    });
    Ok((text, intent, context))
}
fn validate_budget(v: &Value, what: &str) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    let (mut seen, mut total_chars) = (1usize, 0usize);
    while let Some((x, depth)) = stack.pop() {
        if depth > 100 {
            return Err(err(format!("{what} nesting exceeds 100")));
        }
        match x {
            Value::String(s) => {
                total_chars += s.chars().count();
                if total_chars > 1_000_000 {
                    return Err(err(format!(
                        "{what} total string/key chars exceeds 1000000"
                    )));
                }
            }
            Value::Array(a) => {
                for y in a {
                    seen += 1;
                    if seen > 100_000 {
                        return Err(err(format!("{what} exceeds 100000 nodes")));
                    }
                    stack.push((y, depth + 1));
                }
            }
            Value::Object(o) => {
                for (k, y) in o {
                    total_chars += k.chars().count();
                    if total_chars > 1_000_000 {
                        return Err(err(format!(
                            "{what} total string/key chars exceeds 1000000"
                        )));
                    }
                    seen += 1;
                    if seen > 100_000 {
                        return Err(err(format!("{what} exceeds 100000 nodes")));
                    }
                    stack.push((y, depth + 1));
                }
            }
            _ => {}
        }
    }
    Ok(())
}
/// Wave148 core: integer literals outside i64..u64 were silently
/// rounded to f64 by JSON parsing (18446744073709551617 came back as
/// 1.8446744073709552e19), corrupting context identity. Scan the
/// already-validated JSON text (strings skipped) and reject integer
/// literals that cannot round-trip exactly; float literals and digit
/// strings are untouched.
fn check_integer_literals(text: &str) -> Result<(), OrganelleError> {
    let b = text.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                if b[i] == b'-' {
                    i += 1;
                }
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let mut is_float = false;
                if i < b.len() && b[i] == b'.' {
                    is_float = true;
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                    is_float = true;
                    i += 1;
                    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                        i += 1;
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if !is_float {
                    let tok = &text[start..i];
                    let exact = tok
                        .parse::<i128>()
                        .map(|n| n >= i64::MIN as i128 && n <= u64::MAX as i128)
                        .unwrap_or(false);
                    if !exact {
                        return Err(err(format!(
                            "context integer literal {} out of exact range i64..u64",
                            echo(tok)
                        )));
                    }
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "parse_context" => {
            check_fields(input, &["text"])?;
            match input.get("text") {
                None => Ok(serde_json::json!({"context": {}})),
                Some(v) if !v.is_string() => {
                    Err(err(format!("text must be a string, got {}", shape(v))))
                }
                Some(v) if v.as_str() == Some("") => Ok(serde_json::json!({"context": {}})),
                Some(v) => {
                    let t = v.as_str().unwrap();
                    if t.chars().count() > 1_000_000 {
                        return Err(err("text too large"));
                    }
                    let v: Value = serde_json::from_str::<StrictValue>(t)
                        .map(|v| v.0)
                        .map_err(|e| err(format!("context must be valid JSON: {e}")))?;
                    if !v.is_object() {
                        return Err(err(format!(
                            "context must be a JSON object, got {}",
                            shape(&v)
                        )));
                    }
                    check_integer_literals(t)?;
                    validate_budget(&v, "context")?;
                    Ok(serde_json::json!({"context": v}))
                }
            }
        }
        "route_packet" => {
            check_fields(input, &["packet", "route"])?;
            // FairyFuse backend route_command supplied as `route` dict;
            // packet normalization + channel stamps exact. The backend
            // receives text[:4096], intent, context (echoed for parity).
            object_field(input, "route")?;
            object_field(input, "packet")?;
            validate_budget(&input["route"], "route")?;
            if let Some(p) = input["packet"].get("payload") {
                if !p.is_null() {
                    validate_budget(p, "packet.payload")?;
                }
            }
            let (text, intent, context) = packet_fields(&input["packet"])?;
            let mut route = input["route"].as_object().unwrap().clone();
            route.insert(
                "engine_channel".into(),
                serde_json::json!("cpu_fairyfuse_ternary"),
            );
            route.insert("outbound_state".into(), serde_json::json!("draft_only"));
            let truncated: String = text.chars().take(4096).collect();
            Ok(serde_json::json!({"route": Value::Object(route),
                "backend_text": truncated, "backend_intent": intent,
                "backend_context": context}))
        }
        "heartbeat" => {
            check_fields(input, &["created_at", "cycle", "pid", "status"])?;
            // Wave148: missing vs null vs mistyped distinct per field
            // (was one conflated "required" for every failure).
            let identity_field = |key: &str| -> Result<String, OrganelleError> {
                let v = input
                    .get(key)
                    .ok_or_else(|| err(format!("{key}: missing required field")))?;
                let s = v
                    .as_str()
                    .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
                if s.trim().is_empty()
                    || s.trim() != s
                    || s.chars().count() > 4096
                    || s.chars().any(bad_identity_char)
                {
                    return Err(err(format!(
                        "{key} must be non-blank unpadded <=4096 chars, no control/invisible characters"
                    )));
                }
                Ok(s.to_string())
            };
            let created_at = identity_field("created_at")?;
            let status = identity_field("status")?;
            // Wave109: >2^53 loses integer identity in JSON consumers.
            let int_field = |key: &str, min: u64| -> Result<u64, OrganelleError> {
                let v = input
                    .get(key)
                    .ok_or_else(|| err(format!("{key}: missing required field")))?;
                v.as_u64()
                    .filter(|n| *n >= min && *n <= 9_007_199_254_740_991)
                    .ok_or_else(|| {
                        err(format!(
                            "{key} must be an integer in {min}..9007199254740991, got {}",
                            shape(v)
                        ))
                    })
            };
            let cycle = int_field("cycle", 0)?;
            let pid = int_field("pid", 1)?;
            Ok(serde_json::json!({
                "schema": "lucidota.fairyfuse.ternary_router_heartbeat.v1",
                "created_at": created_at,
                "cycle": cycle, "pid": pid,
                "always_on": true, "engine_channel": "cpu_fairyfuse_ternary",
                "status": status}))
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
        name: "ternary-router".to_string(),
        codon: "tu".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference FairyFuse ternary router organelle (ALGOS ternary_router.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "parse_context".to_string(),
                description: "Parse context JSON object string; text optional, missing or empty text gives empty context; duplicate JSON keys rejected at any depth; context must be a JSON object; integer literals must fit exact range i64..u64; context budget 100000 nodes, 1000000 total string/key chars, nesting depth 100".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "route_packet".to_string(),
                description: "Normalize packet + merge supplied backend route; packet and route required objects; packet string fields may be null; identity fields unpadded at most 4096 chars with no control/invisible characters; ontology_terms unique non-blank unpadded, total at most 1000000 chars; payload object or null; route and payload budget 100000 nodes, 1000000 total string/key chars, nesting depth 100; backend_text truncated to 4096 chars; intent defaults to bytewax_rete_bandit; engine_channel and outbound_state overwritten".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet","route"],"properties":{"packet":{"type":"object","additionalProperties":false,"properties":{"text_surface":{"type":"string","maxLength":1000000},"raw_command":{"type":"string","maxLength":1000000},"text":{"type":"string","maxLength":1000000},"normalized_intent":{"type":"string","maxLength":4096},"intent":{"type":"string","maxLength":4096},"source":{"type":"string","maxLength":4096},"source_ref":{"type":"string","maxLength":4096},"epistemic_flag":{"type":"string","maxLength":4096},"ontology_terms":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"payload":{"type":"object"}}},"route":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "heartbeat".to_string(),
                description: "Daemon heartbeat receipt shape; created_at and status non-blank unpadded at most 4096 chars with no control/invisible characters; cycle integer 0..9007199254740991; pid integer 1..9007199254740991".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["created_at","cycle","pid","status"],"properties":{"created_at":{"type":"string","minLength":1,"maxLength":4096},"cycle":{"type":"integer","minimum":0,"maximum":9007199254740991u64},"pid":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"status":{"type":"string","minLength":1,"maxLength":4096}}}),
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
