//! ref-etl-flows (codon `e6`) — port of ingest-etl/etl-stage+etl-guard+etl-harness flow.rs (A61/A62/A63) (batch10 lane AB). ReadOnly, Proven.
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
/// Wave102: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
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
fn validate_elements(
    elems: &[Value],
    statuses: &[&str],
    harness: bool,
    what: &str,
) -> Result<(), OrganelleError> {
    let mut seen_ids = std::collections::HashSet::new();
    // Wave102: total element-size budget; per-element cap alone
    // allowed ~400MB cloned/echoed whole.
    let mut total = 0usize;
    for (ei, c) in elems.iter().enumerate() {
        if !c.is_object() {
            return Err(err(format!(
                "{what}[{ei}]: expected object, got {}",
                shape(c)
            )));
        }
        // Mistyped gating is checked before status so a bogus status
        // cannot mask it.
        if harness {
            if let Some(g) = c.get("gating") {
                if !g.is_boolean() {
                    return Err(err(format!(
                        "{what}[{ei}].gating: expected boolean, got {}",
                        shape(g)
                    )));
                }
            }
        }
        match c.get("status") {
            None => return Err(err(format!("{what}[{ei}].status: missing required field"))),
            Some(v) => match v.as_str() {
                Some(st) if statuses.contains(&st) => {}
                Some(st) => {
                    return Err(err(format!(
                        "{what}[{ei}].status: must be {}, got {}",
                        statuses.join("/"),
                        echo(st)
                    )))
                }
                None => {
                    return Err(err(format!(
                        "{what}[{ei}].status: expected string, got {}",
                        shape(v)
                    )))
                }
            },
        }
        // id/name are identities echoed in verdicts when present.
        for key in ["id", "name"] {
            if let Some(v) = c.get(key) {
                let s = v.as_str().ok_or_else(|| {
                    err(format!(
                        "{what}[{ei}].{key}: expected string, got {}",
                        shape(v)
                    ))
                })?;
                if !canonical(s) {
                    return Err(err(format!("{what}[{ei}].{key}: canonical identity required (non-blank unpadded string)")));
                }
                if key == "id" && !seen_ids.insert(s.to_string()) {
                    return Err(err(format!("duplicate id {}", echo(s))));
                }
            }
        }
        // Passthrough echo clones elements; bound each element's payload.
        let size = serde_json::to_string(c)
            .map(|s| s.len())
            .unwrap_or(usize::MAX);
        if size > 4096 {
            return Err(err("check/suite element exceeds 4096 cap"));
        }
        total += size;
        if total > 10_000_000 {
            return Err(err("elements total size exceeds 10000000 budget"));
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "accounting" => {
            check_fields(input, &["items_in", "outcomes", "unchanged_skipped"])?;
            let req_u64 = |key: &str| -> Result<u64, OrganelleError> {
                let v = field(input, key)?;
                v.as_u64().ok_or_else(|| {
                    err(format!(
                        "{key}: expected non-negative integer, got {}",
                        shape(v)
                    ))
                })
            };
            let i = req_u64("items_in")?;
            let o = req_u64("outcomes")?;
            let u = req_u64("unchanged_skipped")?;
            let holds = i as u128 == o as u128 + u as u128;
            Ok(serde_json::json!({"holds":holds,"items_in":i,"published":o,"unchanged_skipped":u}))
        }
        "guard_verdict" => {
            check_fields(input, &["checks"])?;
            let checks_v = field(input, "checks")?;
            let checks = checks_v
                .as_array()
                .ok_or_else(|| err(format!("checks: expected array, got {}", shape(checks_v))))?;
            cap_len(checks.len(), "checks")?;
            if checks.is_empty() {
                return Err(err("checks required (non-empty array)"));
            }
            validate_elements(
                checks,
                &["Passed", "Failed", "Unavailable", "Simulated", "Stub"],
                false,
                "checks",
            )?;
            let failed: Vec<Value> = checks
                .iter()
                .filter(|c| c["status"].as_str() == Some("Failed"))
                .cloned()
                .collect();
            let gaps: Vec<Value> = checks
                .iter()
                .filter(|c| {
                    matches!(
                        c["status"].as_str(),
                        Some("Unavailable") | Some("Simulated") | Some("Stub")
                    )
                })
                .cloned()
                .collect();
            let verdict = if !failed.is_empty() {
                "Fail"
            } else if !gaps.is_empty() {
                "Incomplete"
            } else {
                "Pass"
            };
            Ok(serde_json::json!({"verdict":verdict,"failed":failed,"gaps":gaps}))
        }
        "harness_verdict" => {
            check_fields(input, &["suites"])?;
            let suites_v = field(input, "suites")?;
            let suites = suites_v
                .as_array()
                .ok_or_else(|| err(format!("suites: expected array, got {}", shape(suites_v))))?;
            cap_len(suites.len(), "suites")?;
            if suites.is_empty() {
                return Err(err("suites required (non-empty array)"));
            }
            validate_elements(
                suites,
                &[
                    "Passed",
                    "Failed",
                    "Unavailable",
                    "Simulated",
                    "Stub",
                    "Fabricated",
                ],
                true,
                "suites",
            )?;
            let gating: Vec<Value> = suites
                .iter()
                .filter(|s| {
                    s["gating"].as_bool().unwrap_or(false) && s["status"].as_str() == Some("Failed")
                })
                .cloned()
                .collect();
            let gaps: Vec<Value> = suites
                .iter()
                .filter(|s| {
                    matches!(
                        s["status"].as_str(),
                        Some("Stub") | Some("Simulated") | Some("Fabricated")
                    )
                })
                .cloned()
                .collect();
            let verdict = if !gating.is_empty() {
                "Blocked"
            } else if !gaps.is_empty() {
                "Incomplete"
            } else {
                "Released"
            };
            Ok(serde_json::json!({"verdict":verdict,"gating_failures":gating,"gaps":gaps}))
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
        name: "etl-flows".to_string(),
        codon: "e6".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference ETL stage guard harness verdict kernels (A61 A62 A63 port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "accounting".to_string(),
                description: "Stage accounting identity items_in=outcomes+unchanged; non-negative integers".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"items_in":{"type":"integer","minimum":0},"outcomes":{"type":"integer","minimum":0},"unchanged_skipped":{"type":"integer","minimum":0}},"required":["items_in","outcomes","unchanged_skipped"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "guard_verdict".to_string(),
                description: "Guard verdict from check statuses; status required; canonical identity id/name; unique id; extra element fields pass through; 4096 serialized element cap; 10000000 total element size".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"checks":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","required":["status"],"properties":{"status":{"type":"string","enum":["Passed","Failed","Unavailable","Simulated","Stub"]},"id":{"type":"string","minLength":1,"maxLength":4096},"name":{"type":"string","minLength":1,"maxLength":4096}}}}},"required":["checks"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "harness_verdict".to_string(),
                description: "Harness verdict from suite statuses+gating; status required; gating defaults to false; canonical identity id/name; unique id; extra element fields pass through; 4096 serialized element cap; 10000000 total element size".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"suites":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","required":["status"],"properties":{"status":{"type":"string","enum":["Passed","Failed","Unavailable","Simulated","Stub","Fabricated"]},"id":{"type":"string","minLength":1,"maxLength":4096},"name":{"type":"string","minLength":1,"maxLength":4096},"gating":{"type":"boolean"}}}}},"required":["suites"]}),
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
