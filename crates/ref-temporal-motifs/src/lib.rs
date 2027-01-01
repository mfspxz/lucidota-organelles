//! ref-temporal-motifs (codon `tm`) — exact port of
//! remote-migrations/diogenes/ALGOS/temporal_motifs.py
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

/// Wave139: extended invisible set (variation selectors incl.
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
/// Wave139: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave139: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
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
    // Wave139: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
/// Wave101: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
/// Wave101: iterative passthrough size accounting with early cap exit
/// (strings/keys/numbers; structure counted per node).
fn value_size_capped(v: &Value, cap: usize) -> Option<usize> {
    let mut total = 0usize;
    let mut stack: Vec<&Value> = vec![v];
    while let Some(x) = stack.pop() {
        total = total.saturating_add(1);
        match x {
            Value::String(s) => total = total.saturating_add(s.len()),
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => {
                for (k, val) in o {
                    total = total.saturating_add(k.len());
                    stack.push(val);
                }
            }
            _ => {}
        }
        if total > cap {
            return None;
        }
    }
    Some(total)
}
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
fn key_name(input: &Value) -> Result<String, OrganelleError> {
    match input.get("key") {
        None => Ok("type".to_string()),
        // Wave101: invisible/bidi key names minted lookalikes.
        Some(Value::String(s)) if canonical_id(s) => Ok(s.clone()),
        Some(Value::String(_)) => Err(err("key: non-empty unpadded canonical string required")),
        Some(v) => Err(err(format!("key: expected string, got {}", shape(v)))),
    }
}
fn key_of(e: &Value, key: &str, ctx: &str) -> Result<String, OrganelleError> {
    // Wave139: element context; missing vs null vs mistyped distinct.
    if !e.is_object() {
        return Err(err(format!("{ctx}: expected object, got {}", shape(e))));
    }
    let v = e
        .get(key)
        .ok_or_else(|| err(format!("{ctx}.{key}: missing required field")))?;
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{ctx}.{key}: expected string, got {}", shape(v))))?;
    if !canonical_id(s) {
        return Err(err(format!(
            "{ctx}.{key}: non-blank unpadded canonical string required"
        )));
    }
    Ok(s.to_string())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sessionize" => {
            check_fields(input, &["events", "gap_seconds"])?;
            let gap = num_or(input, "gap_seconds", 1800.0)?;
            if gap < 0.0 {
                return Err(err("gap_seconds must be non-negative"));
            }
            let mut events: Vec<(f64, Value)> = Vec::new();
            let events_v = field(input, "events")?;
            let raw_events = events_v
                .as_array()
                .ok_or_else(|| err(format!("events: expected array, got {}", shape(events_v))))?;
            cap_len(raw_events.len(), "events")?;
            // Wave101: events pass through preserved but were cloned
            // whole with no total size budget. Budget before cloning.
            let mut total_size = 0usize;
            for e in raw_events {
                let size = value_size_capped(e, 10_000_000)
                    .ok_or_else(|| err("events total size budget exceeded (10000000 bytes)"))?;
                total_size = total_size.saturating_add(size);
                if total_size > 10_000_000 {
                    return Err(err("events total size budget exceeded (10000000 bytes)"));
                }
            }
            for (ei, e) in raw_events.iter().enumerate() {
                if !e.is_object() {
                    return Err(err(format!(
                        "events[{ei}]: expected object, got {}",
                        shape(e)
                    )));
                }
                let t = num(e, "t").map_err(|err| {
                    OrganelleError::new("rejected", format!("events[{ei}].{}", err.message))
                })?;
                events.push((t, e.clone()));
            }
            events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let (mut sessions, mut cur, mut last): (Vec<Vec<Value>>, Vec<Value>, Option<f64>) =
                (vec![], vec![], None);
            for (t, e) in events {
                if !cur.is_empty() && last.map(|l| t - l > gap).unwrap_or(false) {
                    sessions.push(std::mem::take(&mut cur));
                }
                cur.push(e);
                last = Some(t);
            }
            if !cur.is_empty() {
                sessions.push(cur);
            }
            Ok(serde_json::json!({"sessions": sessions,
                "n_sessions": sessions.len(),
                "sizes": sessions.iter().map(|s| s.len()).collect::<Vec<_>>()}))
        }
        "bursts" => {
            check_fields(input, &["events", "key"])?;
            let key = key_name(input)?;
            let events_v = field(input, "events")?;
            let events = events_v
                .as_array()
                .ok_or_else(|| err(format!("events: expected array, got {}", shape(events_v))))?;
            cap_len(events.len(), "events")?;
            let mut counts: Vec<(String, i64)> = Vec::new();
            let mut index: std::collections::HashMap<String, usize> = Default::default();
            for (ei, e) in events.iter().enumerate() {
                let k = key_of(e, &key, &format!("events[{ei}]"))?;
                if let Some(&i) = index.get(&k) {
                    counts[i].1 += 1;
                } else {
                    index.insert(k.clone(), counts.len());
                    counts.push((k, 1));
                }
            }
            if counts.is_empty() {
                return Ok(serde_json::json!({"bursts": []}));
            }
            let mean = counts.iter().map(|c| c.1 as f64).sum::<f64>() / counts.len() as f64;
            let sd_raw = (counts
                .iter()
                .map(|c| (c.1 as f64 - mean).powi(2))
                .sum::<f64>()
                / counts.len() as f64)
                .sqrt();
            let sd = if sd_raw == 0.0 { 1.0 } else { sd_raw };
            Ok(serde_json::json!({"bursts": counts.iter()
                .filter(|c| c.1 as f64 >= mean)
                .map(|c| serde_json::json!({"key": c.0, "count": c.1,
                    "z_score": (c.1 as f64 - mean) / sd}))
                .collect::<Vec<_>>()}))
        }
        "motifs" => {
            check_fields(input, &["sessions", "key", "min_support"])?;
            let key = key_name(input)?;
            let min_support = match input.get("min_support") {
                None => 2,
                Some(v) => v.as_i64().filter(|m| *m >= 1).ok_or_else(|| {
                    err(format!(
                        "min_support: expected integer >= 1, got {}",
                        shape(v)
                    ))
                })?,
            };
            let sessions_v = field(input, "sessions")?;
            let raw_sessions = sessions_v.as_array().ok_or_else(|| {
                err(format!(
                    "sessions: expected array, got {}",
                    shape(sessions_v)
                ))
            })?;
            cap_len(raw_sessions.len(), "sessions")?;
            let mut counts: Vec<(Vec<String>, i64)> = Vec::new();
            let mut index: std::collections::HashMap<Vec<String>, usize> = Default::default();
            let mut total_events = 0usize;
            for (si, s) in raw_sessions.iter().enumerate() {
                let session = s.as_array().ok_or_else(|| {
                    err(format!("sessions[{si}]: expected array, got {}", shape(s)))
                })?;
                total_events += session.len();
                cap_len(total_events, "session events")?;
                if session.is_empty() {
                    return Err(err("sessions must be non-empty"));
                }
                let pattern: Vec<String> = session
                    .iter()
                    .enumerate()
                    .map(|(ei, e)| key_of(e, &key, &format!("sessions[{si}][{ei}]")))
                    .collect::<Result<_, _>>()?;
                if let Some(&i) = index.get(&pattern) {
                    counts[i].1 += 1;
                } else {
                    index.insert(pattern.clone(), counts.len());
                    counts.push((pattern, 1));
                }
            }
            Ok(serde_json::json!({"motifs": counts.iter()
                .filter(|c| c.1 >= min_support)
                .map(|c| serde_json::json!({"pattern": c.0, "support": c.1}))
                .collect::<Vec<_>>()}))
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
        name: "temporal-motifs".to_string(),
        codon: "tm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference temporal motifs organelle (ALGOS temporal_motifs.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "sessionize".to_string(),
                description: "Split events into sessions by time gap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","items":{"type":"object","required":["t"],"properties":{"t":{"type":"number"}}},"maxItems":100000},"gap_seconds":{"type":"number","minimum":0,"default":1800}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bursts".to_string(),
                description: "Burst z-scores per key value".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","items":{"type":"object"},"maxItems":100000},"key":{"type":"string","minLength":1,"maxLength":4096,"default":"type","description":"dynamic event field name; handler-enforced canonical identity on key and values"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "motifs".to_string(),
                description: "Session pattern support mining".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sessions"],"properties":{"sessions":{"type":"array","items":{"type":"array","items":{"type":"object"},"maxItems":100000},"maxItems":100000},"key":{"type":"string","minLength":1,"maxLength":4096,"default":"type","description":"dynamic event field name; handler-enforced canonical identity on key and values"},"min_support":{"type":"integer","minimum":1,"default":2}}}),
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
