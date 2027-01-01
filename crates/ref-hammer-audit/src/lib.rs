//! ref-hammer-audit (codon `ha`) — port of remote-migrations/diogenes/scripts/groq_hammer_audit.py (A68)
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
/// Wave144: duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(serde_json::Value);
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
                Ok(StrictValue(serde_json::Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(serde_json::Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(serde_json::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {k:?}"
                        )));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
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
fn ident(s: &str) -> bool {
    // Wave105: invisible/bidi lookalikes were distinct identities.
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

#[allow(dead_code)]
fn str_list_named(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{name} capped at 100000")));
    }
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
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    field(input, key)?
        .as_str()
        .map(String::from)
        .ok_or_else(|| {
            err(format!(
                "{key} must be a string, got {}",
                shape(&input[key])
            ))
        })
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const LAW_PROMPT: &str = "You are a LUCIDOTA law auditor. Review this Python script for violations.\nFlag ONLY real issues; do not flag style or minor nits.\n\nLaw checks:\n1. RAW_GRAPH_WRITE — direct INSERT/UPDATE to lucidota_go.graph_item or lucidota_go.graph_edge\n   without going through a command_envelope_uuid or graph_materialization_helper\n2. MISSING_WORKER_CONTRACT — ABSURD worker that lacks absurd_worker_contracts.py validation\n3. SLOP — any function >10× PocketFlow (~100 LOC), i.e. >1000 LOC\n4. MISSING_RECEIPT — script claims completion but writes no receipt to 05_OUTPUTS/\n5. AMBIENT_GRAPH_TRUTH — script constructs \"canonical\" graph facts in memory then persists\n   without the promotion gate\n\nReturn JSON only, no prose:\n{\n  \"violations\": [\n    {\"law\": \"RAW_GRAPH_WRITE|MISSING_WORKER_CONTRACT|SLOP|MISSING_RECEIPT|AMBIENT_GRAPH_TRUTH\",\n     \"line\": <int or null>, \"detail\": \"<one sentence>\"}\n  ],\n  \"verdict\": \"CLEAN\" | \"VIOLATIONS_FOUND\"\n}\n\nScript path: {path}\nScript content:\n---\n{content}\n---";
fn opt_u64(input: &Value, key: &str, default: u64, cap: u64) -> Result<usize, OrganelleError> {
    match input.get(key) {
        None => Ok(default as usize),
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| {
                err(format!(
                    "{key} must be a non-negative integer, got {}",
                    shape(v)
                ))
            })?;
            if n > cap {
                return Err(err(format!("{key} exceeds {cap}")));
            }
            Ok(n as usize)
        }
    }
}
const LAWS: [&str; 5] = [
    "RAW_GRAPH_WRITE",
    "MISSING_WORKER_CONTRACT",
    "SLOP",
    "MISSING_RECEIPT",
    "AMBIENT_GRAPH_TRUTH",
];
fn validate_finding(f: &Value) -> Result<(usize, &str), String> {
    let obj = f
        .as_object()
        .ok_or_else(|| format!("finding must be an object, got {}", shape(f)))?;
    for k in obj.keys() {
        if !["violations", "verdict"].contains(&k.as_str()) {
            return Err(format!("unknown finding field {}", echo(k)));
        }
    }
    let violations = match obj.get("violations") {
        None => return Err("violations: missing required field".to_string()),
        Some(v) => v
            .as_array()
            .ok_or_else(|| format!("violations must be an array, got {}", shape(v)))?,
    };
    let verdict = match obj.get("verdict") {
        None => return Err("verdict: missing required field".to_string()),
        Some(v) => v
            .as_str()
            .ok_or_else(|| format!("verdict must be a string, got {}", shape(v)))?,
    };
    if !matches!(verdict, "CLEAN" | "VIOLATIONS_FOUND" | "PARSE_ERROR") {
        return Err("unknown verdict".to_string());
    }
    if verdict == "CLEAN" && !violations.is_empty() {
        return Err("CLEAN verdict with violations".to_string());
    }
    if verdict == "VIOLATIONS_FOUND" && violations.is_empty() {
        return Err("VIOLATIONS_FOUND verdict without violations".to_string());
    }
    if violations.len() > 100_000 {
        return Err("violations exceeds 100000".to_string());
    }
    for (i, v) in violations.iter().enumerate() {
        let v = v
            .as_object()
            .ok_or_else(|| format!("violations[{i}] must be an object, got {}", shape(v)))?;
        for k in v.keys() {
            if !["law", "line", "detail"].contains(&k.as_str()) {
                return Err(format!("unknown violation field {}", echo(k)));
            }
        }
        let law = match v.get("law") {
            None => return Err("law: missing required field".to_string()),
            Some(x) => x
                .as_str()
                .ok_or_else(|| format!("law must be a string, got {}", shape(x)))?,
        };
        if !LAWS.contains(&law) {
            return Err(format!("unknown law {}", echo(law)));
        }
        match v.get("line") {
            None => return Err("line: missing required field".to_string()),
            Some(Value::Null) => {}
            Some(n) if n.as_u64().is_some() => {}
            Some(n) => {
                return Err(format!(
                    "line must be a non-negative integer or null, got {}",
                    shape(n)
                ))
            }
        }
        // Wave144: invisible/control-laden detail echoed into receipts.
        match v.get("detail") {
            None => return Err("detail: missing required field".to_string()),
            Some(x) => {
                let d = x
                    .as_str()
                    .ok_or_else(|| format!("detail must be a string, got {}", shape(x)))?;
                if d.trim().is_empty()
                    || d.chars().count() > 4096
                    || d.chars().any(|c| c.is_control() || is_invisible(c))
                {
                    return Err(
                        "detail must be a canonical non-blank string <=4096 chars".to_string()
                    );
                }
            }
        }
    }
    Ok((violations.len(), verdict))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "prompt" => {
            check_fields(input, &["path", "content", "max_chars"])?;
            let max = opt_u64(input, "max_chars", 6000, 1_000_000)?;
            let path = text_of(input, "path")?;
            if !ident(&path) {
                return Err(err("path must be non-blank unpadded"));
            }
            let raw_content = text_of(input, "content")?;
            if raw_content.chars().count() > 1_000_000 {
                return Err(err("content exceeds 1000000 chars"));
            }
            let content: String = raw_content.chars().take(max).collect();
            // Intended {path}/{content} substitution, single-pass so a
            // placeholder inside path/content is never re-expanded. Source
            // _LAW_PROMPT.format() crashes on its unescaped JSON braces
            // (KeyError) — port does the intended substitution, labelled.
            let (pre, rest) = LAW_PROMPT.split_once("{path}").unwrap();
            let (mid, post) = rest.split_once("{content}").unwrap();
            Ok(serde_json::json!({"prompt": format!("{pre}{path}{mid}{content}{post}")}))
        }
        "parse_response" => {
            check_fields(input, &["text"])?;
            if text_of(input, "text")?.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            // _call_groq fence strip + json.loads; PARSE_ERROR on failure,
            // including well-formed JSON that is not a valid finding.
            let mut text = text_of(input, "text")?.trim().to_string();
            if text.starts_with("```") {
                text = text.split("```").nth(1).unwrap_or("").to_string();
                if text.starts_with("json") {
                    text = text[4..].to_string();
                }
            }
            // Wave144: duplicate keys in the auditor response were
            // silently last-wins (verdict overwrite).
            match serde_json::from_str::<StrictValue>(&text).map(|StrictValue(v)| v) {
                Ok(v) => match validate_finding(&v) {
                    Ok(_) => Ok(v),
                    Err(e) => Ok(serde_json::json!({"violations": [],
                        "verdict": "PARSE_ERROR", "error": e})),
                },
                Err(e) => Ok(serde_json::json!({"violations": [],
                    "verdict": "PARSE_ERROR", "error": e.to_string()})),
            }
        }
        "receipt" => {
            check_fields(input, &["findings", "ts", "model"])?;
            let model = match input.get("model") {
                None => "llama-3.3-70b-versatile".to_string(),
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| err(format!("model must be a string, got {}", shape(v))))?;
                    if !ident(s) {
                        return Err(err("model must be a canonical non-blank unpadded string"));
                    }
                    s.to_string()
                }
            };
            match input.get("ts") {
                None => return Err(err("ts: missing required field")),
                Some(Value::String(t)) if ident(t) => {}
                Some(v) => {
                    return Err(err(format!(
                        "ts must be a canonical non-blank unpadded string, got {}",
                        shape(v)
                    )))
                }
            }
            let findings = field(input, "findings")?.as_array().ok_or_else(|| {
                err(format!(
                    "findings must be an array, got {}",
                    shape(&input["findings"])
                ))
            })?;
            if findings.len() > 100_000 {
                return Err(err("findings exceeds 100000"));
            }
            let mut total = 0usize;
            let mut clean = 0usize;
            // Wave105: total findings-text budget; findings are cloned
            // into the receipt output.
            let mut budget = 10_000_000usize;
            for f in findings {
                if let Some(vs) = f["violations"].as_array() {
                    for v in vs {
                        if let Some(d) = v["detail"].as_str() {
                            budget = budget
                                .checked_sub(d.len())
                                .ok_or_else(|| err("findings: total text budget exceeded"))?;
                        }
                    }
                }
            }
            let _ = budget;
            for (i, f) in findings.iter().enumerate() {
                let (n, verdict) =
                    validate_finding(f).map_err(|e| err(format!("findings[{i}]: {e}")))?;
                if verdict == "PARSE_ERROR" {
                    return Err(err("PARSE_ERROR finding cannot aggregate into a receipt"));
                }
                total += n;
                if total > 100_000 {
                    return Err(err("violations total exceeds 100000"));
                }
                if verdict == "CLEAN" {
                    clean += 1;
                }
            }
            let pass = total == 0 && clean == findings.len();
            Ok(serde_json::json!({
                "schema": "groq_hammer_audit_v1", "ts": input["ts"],
                "files_audited": findings.len(), "clean": clean,
                "violations_total": total,
                "model": model,
                "findings": findings,
                "status": if pass { "PASS" } else { "VIOLATIONS_FOUND" },
                "exit_code": if pass { 0 } else { 4 }}))
        }
        "recent_filter" => {
            check_fields(input, &["changed", "existing", "max_files"])?;
            let max_files = opt_u64(input, "max_files", 20, 100_000)?;
            // Wave105: total path-text budget on borrowed strings
            // before str_list clones them.
            {
                let mut budget = 10_000_000usize;
                for key in ["changed", "existing"] {
                    if let Some(arr) = input[key].as_array() {
                        for p in arr {
                            if let Some(s) = p.as_str() {
                                budget = budget
                                    .checked_sub(s.len())
                                    .ok_or_else(|| err("paths: total text budget exceeded"))?;
                            }
                        }
                    }
                }
            }
            let existing = str_list_named(field(input, "existing")?, "existing")?;
            let changed = str_list_named(field(input, "changed")?, "changed")?;
            if existing.len() > 100_000 || changed.len() > 100_000 {
                return Err(err("changed/existing exceeds 100000"));
            }
            for p in existing.iter().chain(&changed) {
                if !ident(p) || p == "scripts/.py" {
                    return Err(err("paths must be non-blank unpadded"));
                }
            }
            let existing_set: std::collections::HashSet<&str> =
                existing.iter().map(String::as_str).collect();
            let mut targets: Vec<String> = changed
                .into_iter()
                .filter(|p| p.starts_with("scripts/") && p.ends_with(".py"))
                .filter(|p| existing_set.contains(p.as_str()))
                .collect();
            // Python set() then list: order unspecified; sorted here (labelled).
            targets.sort();
            targets.dedup();
            targets.truncate(max_files);
            Ok(serde_json::json!({"targets": targets}))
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
        name: "hammer-audit".to_string(),
        codon: "ha".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq hammer audit law/receipt kernel (scripts/groq_hammer_audit.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "prompt".to_string(),
                description: "Law auditor prompt for one script".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path","content"],"additionalProperties":false,"properties":{"path":{"type":"string","minLength":1,"maxLength":4096},"content":{"type":"string","maxLength":1000000},"max_chars":{"type":"integer","minimum":0,"maximum":1000000,"default":6000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "parse_response".to_string(),
                description: "Parse auditor JSON response (fence strip); duplicate response keys rejected, law enum RAW_GRAPH_WRITE, verdict enum CLEAN, CLEAN iff no violations, line integer or null, detail canonical".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"],"additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "receipt".to_string(),
                description: "Aggregate findings into audit receipt; PARSE_ERROR cannot aggregate, 100000 total violations, detail canonical".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["findings","ts"],"additionalProperties":false,"properties":{"findings":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["violations","verdict"],"properties":{"violations":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["law","line","detail"],"properties":{"law":{"type":"string","enum":["RAW_GRAPH_WRITE","MISSING_WORKER_CONTRACT","SLOP","MISSING_RECEIPT","AMBIENT_GRAPH_TRUTH"],"description":"law enum RAW_GRAPH_WRITE|MISSING_WORKER_CONTRACT|SLOP|MISSING_RECEIPT|AMBIENT_GRAPH_TRUTH"},"line":{"minimum":0,"description":"line integer or null"},"detail":{"type":"string","minLength":1,"maxLength":4096}}}},"verdict":{"type":"string","enum":["CLEAN","VIOLATIONS_FOUND","PARSE_ERROR"],"description":"verdict enum CLEAN|VIOLATIONS_FOUND|PARSE_ERROR; CLEAN iff no violations"}}}},"ts":{"type":"string","minLength":1,"maxLength":4096},"model":{"type":"string","minLength":1,"maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "recent_filter".to_string(),
                description: "Filter changed paths to scripts/*.py existing; canonical paths, sorted deduped scripts/*.py targets".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["changed","existing"],"additionalProperties":false,"properties":{"changed":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"existing":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"max_files":{"type":"integer","minimum":0,"maximum":100000,"default":20}}}),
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
