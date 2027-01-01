//! ref-graph-diff (codon `gx`) — port of pattern-analysis-10x/waves/w4/graphdiff/src/diff.rs (A42) (batch10 lane AB). ReadOnly, Proven.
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

/// Wave135: extended invisible set (variation selectors incl.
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
/// Wave135: name the actual JSON shape; non-object inputs and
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
/// Wave135: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
#[allow(dead_code)]
fn req_object<'a>(
    input: &'a Value,
    key: &str,
) -> Result<&'a serde_json::Map<String, Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_object()
        .ok_or_else(|| err(format!("{key}: expected object, got {}", shape(v))))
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
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "{name}[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value.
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
    let a = f64_list(v, "point")?;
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "diff" => {
            check_fields(input, &["old", "new"])?;
            let old = req_object(input, "old")?;
            let new = req_object(input, "new")?;
            // partition -> {id: [attr_hash,...]} ; classes per diff.rs header.
            let (mut added, mut removed, mut changed, mut mult) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            // Wave102: total name/attr text budget before cloning
            // parts/ids/keys; entry cap alone allowed ~400MB text.
            let mut total_text = 0usize;
            for side in [old, new] {
                for (part, v) in side {
                    let ids = v
                        .as_object()
                        .ok_or_else(|| err("partition must be an object of id -> [attr_hash]"))?;
                    // ':' would make "part:id" detail keys ambiguous
                    // (wave68); identities are length-capped too.
                    total_text += part.len();
                    if !canonical(part) || part.contains(':') {
                        return Err(err(
                            "partition name must be non-blank, unpadded, colon-free",
                        ));
                    }
                    for (id, attrs) in ids {
                        total_text += id.len();
                        if !canonical(id) || id.contains(':') {
                            return Err(err("id must be non-blank, unpadded, colon-free"));
                        }
                        let attrs = attrs
                            .as_array()
                            .ok_or_else(|| err("attr hashes must be an array of strings"))?;
                        total_text += attrs
                            .iter()
                            .map(|a| a.as_str().map(|t| t.len()).unwrap_or(0))
                            .sum::<usize>();
                        if total_text > 10_000_000 {
                            return Err(err("diff total name text exceeds 10000000 budget"));
                        }
                        if attrs
                            .iter()
                            .any(|a| a.as_str().is_none_or(|t| !canonical(t)))
                        {
                            return Err(err("attr hashes must be non-blank unpadded strings"));
                        }
                    }
                }
            }
            // Partitions count too: empty partitions previously
            // bypassed the entry cap entirely (wave68).
            let total: usize = old.len()
                + new.len()
                + [old, new]
                    .iter()
                    .flat_map(|side| side.values())
                    .filter_map(|v| v.as_object())
                    .flat_map(|ids| ids.values())
                    .filter_map(|a| a.as_array())
                    .map(|a| a.len() + 1)
                    .sum::<usize>();
            if total > 100_000 {
                return Err(err("diff input capped at 100000 entries"));
            }
            let mut parts: Vec<String> = old.keys().chain(new.keys()).cloned().collect();
            parts.sort();
            parts.dedup();
            for part in &parts {
                let o = old.get(part).and_then(|v| v.as_object());
                let n = new.get(part).and_then(|v| v.as_object());
                let mut ids: Vec<String> = Vec::new();
                if let Some(o) = o {
                    ids.extend(o.keys().cloned());
                }
                if let Some(n) = n {
                    ids.extend(n.keys().cloned());
                }
                ids.sort();
                ids.dedup();
                for id in ids {
                    let ov = o.and_then(|o| o.get(&id));
                    let nv = n.and_then(|n| n.get(&id));
                    let key = format!("{part}:{id}");
                    match (ov, nv) {
                        (None, Some(_)) => added.push(key),
                        (Some(_), None) => removed.push(key),
                        (Some(a), Some(b)) => {
                            let mut av: Vec<String> = a
                                .as_array()
                                .map(|x| {
                                    x.iter()
                                        .filter_map(|v| v.as_str().map(String::from))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let mut bv: Vec<String> = b
                                .as_array()
                                .map(|x| {
                                    x.iter()
                                        .filter_map(|v| v.as_str().map(String::from))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let (ac, bc) = (av.len(), bv.len());
                            av.sort();
                            bv.sort();
                            let mut ad = av.clone();
                            ad.dedup();
                            let mut bd = bv.clone();
                            bd.dedup();
                            if ad != bd {
                                changed.push(key);
                            } else if ac != bc {
                                mult.push(key);
                            }
                        }
                        _ => {}
                    }
                }
            }
            let identical =
                added.is_empty() && removed.is_empty() && changed.is_empty() && mult.is_empty();
            let (added_count, removed_count, changed_count, mult_count) =
                (added.len(), removed.len(), changed.len(), mult.len());
            for list in [&mut added, &mut removed, &mut changed, &mut mult] {
                list.truncate(200);
            }
            Ok(
                serde_json::json!({"identical":identical,"exit_code":if identical{0}else{2},
   "detail_cap":200,"added":added,"removed":removed,"changed":changed,"multiplicity":mult,
   "added_count":added_count,"removed_count":removed_count,"changed_count":changed_count,
   "multiplicity_count":mult_count}),
            )
        }
        "exit_code" => {
            check_fields(input, &["identical"])?;
            let identical_v = field(input, "identical")?;
            let identical = identical_v.as_bool().ok_or_else(|| {
                err(format!(
                    "identical: expected boolean, got {}",
                    shape(identical_v)
                ))
            })?;
            Ok(serde_json::json!({"exit_code": if identical { 0 } else { 2 }, "error_code": 1}))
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
        name: "graph-diff".to_string(),
        codon: "gx".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference graph snapshot content-hash diff (diff.rs A42 port)".to_string(),
        contracts: vec![
            Contract {
                op: "diff".to_string(),
                description:
                    "Added/removed/changed/multiplicity diff of caller-supplied partitions"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["old","new"],"properties":{"old":{"type":"object","description":"canonical colon-free partition/id/attr names, 100000 entry and 10000000 total-text caps (handler-enforced)","additionalProperties":{"type":"object","additionalProperties":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}}}},"new":{"type":"object","description":"canonical colon-free partition/id/attr names, 100000 entry and 10000000 total-text caps (handler-enforced)","additionalProperties":{"type":"object","additionalProperties":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "exit_code".to_string(),
                description: "Diff exit code convention".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["identical"],"properties":{"identical":{"type":"boolean","description":"maps to exit_code 0 if true, 2 if false (handler-enforced)"}}}),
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
