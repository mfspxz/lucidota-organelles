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

fn bad_identity_char(c: char) -> bool {
    // Wave109: identity fields rejected control characters only, so
    // bidi/invisible lookalikes passed as distinct intents/sources/terms.
    c.is_control()
        || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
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
                        return Err(serde::de::Error::custom(format!("duplicate key {k:?}")));
                    }
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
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
    check_fields(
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
                    "packet.{k} must be unpadded, <=4096 chars, no control characters"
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
                return Err(err(format!("packet.{k} must be a string")));
            }
        }
    }
    if let Some(v) = packet.get("ontology_terms") {
        if !v.is_null() {
            let terms = v
                .as_array()
                .ok_or_else(|| err("packet.ontology_terms must be an array"))?;
            if terms.len() > 100_000 {
                return Err(err("packet.ontology_terms too large"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut total_chars = 0usize;
            for t in terms {
                let t = t
                    .as_str()
                    .filter(|t| {
                        !t.trim().is_empty()
                            && t.trim() == *t
                            && t.chars().count() <= 4096
                            && !t.chars().any(bad_identity_char)
                    })
                    .ok_or_else(|| err("ontology_terms must be non-blank unpadded strings"))?;
                // Wave109: per-term cap but no total; terms are cloned
                // into backend_context (300 x 4096 chars passed).
                total_chars += t.chars().count();
                if total_chars > 1_000_000 {
                    return Err(err("ontology_terms total chars exceeds 1000000"));
                }
                if !seen.insert(t) {
                    return Err(err("ontology_terms must be unique"));
                }
            }
        }
    }
    if let Some(v) = packet.get("payload") {
        if !v.is_null() && !v.is_object() {
            return Err(err("packet.payload must be an object"));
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "parse_context" => {
            check_fields(input, &["text"])?;
            match input.get("text") {
                None => Ok(serde_json::json!({"context": {}})),
                Some(v) if !v.is_string() => Err(err("text must be a string")),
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
                        return Err(err("context must be a JSON object"));
                    }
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
            if !input["route"].is_object() {
                return Err(err("route object required"));
            }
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
            let created_at = text_of(input, "created_at")?;
            let status = text_of(input, "status")?;
            if created_at.trim().is_empty()
                || status.trim().is_empty()
                || created_at.trim() != created_at
                || status.trim() != status
                || created_at.chars().count() > 4096
                || status.chars().count() > 4096
                || created_at.chars().any(bad_identity_char)
                || status.chars().any(bad_identity_char)
            {
                return Err(err(
                    "created_at and status must be non-blank unpadded <=4096 chars, no control characters",
                ));
            }
            // Wave109: >2^53 loses integer identity in JSON consumers.
            let cycle = input["cycle"]
                .as_u64()
                .filter(|c| *c <= 9_007_199_254_740_991)
                .ok_or_else(|| err("cycle required (non-negative integer <=2^53-1)"))?;
            let pid = input["pid"]
                .as_u64()
                .filter(|p| *p > 0 && *p <= 9_007_199_254_740_991)
                .ok_or_else(|| err("pid required (positive integer <=2^53-1)"))?;
            Ok(serde_json::json!({
                "schema": "lucidota.fairyfuse.ternary_router_heartbeat.v1",
                "created_at": created_at,
                "cycle": cycle, "pid": pid,
                "always_on": true, "engine_channel": "cpu_fairyfuse_ternary",
                "status": status}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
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
                description: "Parse context JSON object string".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "route_packet".to_string(),
                description: "Normalize packet + merge supplied backend route".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet","route"],"properties":{"packet":{"type":"object","additionalProperties":false,"properties":{"text_surface":{"type":"string","maxLength":1000000},"raw_command":{"type":"string","maxLength":1000000},"text":{"type":"string","maxLength":1000000},"normalized_intent":{"type":"string","maxLength":4096},"intent":{"type":"string","maxLength":4096},"source":{"type":"string","maxLength":4096},"source_ref":{"type":"string","maxLength":4096},"epistemic_flag":{"type":"string","maxLength":4096},"ontology_terms":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"payload":{"type":"object"}}},"route":{"type":"object"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "heartbeat".to_string(),
                description: "Daemon heartbeat receipt shape".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["created_at","cycle","pid","status"],"properties":{"created_at":{"type":"string","minLength":1,"maxLength":4096},"cycle":{"type":"integer","minimum":0,"maximum":9007199254740991u64},"pid":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"status":{"type":"string","minLength":1,"maxLength":4096}}}),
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
