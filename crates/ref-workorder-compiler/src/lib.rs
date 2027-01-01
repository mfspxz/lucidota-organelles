//! ref-workorder-compiler (codon `wc`) — port of remote-migrations/diogenes/scripts/groq_workorder_compiler.py (A78)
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required, got {}", shape(v))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

/// Wave100: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
/// Wave100: iterative passthrough size accounting with early cap exit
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "compile" => {
            check_fields(
                input,
                &["workflows", "batch_size", "generated_at", "source_path"],
                "input",
            )?;
            // Optionals before workflows: mistyped batch_size /
            // generated_at / source_path must not be masked by
            // workflows shape/cap errors (wave67).
            let batch_size = match input.get("batch_size") {
                None => 8usize,
                Some(v) => v.as_u64().filter(|n| *n >= 1).ok_or_else(|| {
                    err(format!(
                        "batch_size must be a positive integer, got {}",
                        shape(v)
                    ))
                })? as usize,
            };
            for key in ["generated_at", "source_path"] {
                if let Some(v) = input.get(key) {
                    if !v.is_null() && v.as_str().is_none() {
                        return Err(err(format!(
                            "{key}: expected string or null, got {}",
                            shape(v)
                        )));
                    }
                    if v.as_str().is_some_and(|s| s.chars().count() > 1_000_000) {
                        return Err(err(format!("{key} exceeds 1000000 chars")));
                    }
                }
            }
            let workflows_ref = req_array(input, "workflows")?;
            // Wave100: caps before clone; total passthrough size was
            // unbounded (and duplicated into batches).
            if workflows_ref.len() > 100_000 {
                return Err(err("workflows exceeds 100000"));
            }
            if value_size_capped(&input["workflows"], 10_000_000).is_none() {
                return Err(err("workflows total size capped at 10000000 bytes"));
            }
            let workflows = workflows_ref.clone();
            let batches: Vec<Value> = workflows
                .chunks(batch_size)
                .map(|c| Value::Array(c.to_vec()))
                .collect();
            Ok(serde_json::json!({
                "schema": "lucidota.groq.workorder_compiler.v1",
                "generated_at": input["generated_at"],
                "source_path": input["source_path"],
                "workflow_count": workflows.len(),
                "batch_size": batch_size,
                "batch_count": batches.len(),
                "workflows": workflows, "batches": batches}))
        }
        "latest" => {
            check_fields(input, &["candidates", "source_dir"], "input")?;
            // sorted(candidates, key=mtime)[-1]; stable for equal mtimes.
            let cands = req_array(input, "candidates")?;
            let source_dir = match input.get("source_dir") {
                None => "",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("source_dir: expected string, got {}", shape(v))))?,
            };
            if cands.len() > 100_000 {
                return Err(err("candidates exceeds 100000"));
            }
            if source_dir.chars().count() > 1_000_000 {
                return Err(err("source_dir exceeds 1000000 chars"));
            }
            if cands.is_empty() {
                return Err(err(format!("no gap workflow receipts in {source_dir}")));
            }
            // Every candidate must name a path and a finite mtime;
            // a missing/mistyped field must not silently sort as
            // epoch or surface as a null path.
            let mut parsed: Vec<(&Value, f64)> = Vec::with_capacity(cands.len());
            for (i, c) in cands.iter().enumerate() {
                check_fields(c, &["path", "mtime"], "candidate")?;
                let path_v = field(c, "path")
                    .map_err(|_| err(format!("candidates[{i}].path: missing required field")))?;
                let path = path_v.as_str().filter(|s| canonical_id(s)).ok_or_else(|| {
                    err(format!(
                        "candidates[{i}].path: expected canonical identity string, got {}",
                        shape(path_v)
                    ))
                })?;
                let _ = path;
                let mtime_v = field(c, "mtime")
                    .map_err(|_| err(format!("candidates[{i}].mtime: missing required field")))?;
                if mtime_v.as_u64().is_some_and(|u| u > (1u64 << 53))
                    || mtime_v
                        .as_i64()
                        .is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
                {
                    return Err(err(format!(
                        "candidates[{i}].mtime: integer beyond exact f64 range (2^53)"
                    )));
                }
                let mtime = mtime_v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                    err(format!(
                        "candidates[{i}].mtime: expected finite number, got {}",
                        shape(mtime_v)
                    ))
                })?;
                parsed.push((c, mtime));
            }
            let mut best = parsed[0];
            for cand in &parsed[1..] {
                if cand.1 >= best.1 {
                    best = *cand;
                }
            }
            let best = best.0;
            Ok(serde_json::json!({"path": best["path"]}))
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
        name: "workorder-compiler".to_string(),
        codon: "wc".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq workorder batch compiler (scripts/groq_workorder_compiler.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "compile".to_string(),
                description: "Batch workflows into Groq-safe batches".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["workflows"],"properties":{"workflows":{"type":"array","maxItems":100000,"description":"passthrough, total size capped at 10000000 bytes (handler-enforced)"},"batch_size":{"type":"integer","minimum":1,"description":"default 8 (handler-enforced)"},"generated_at":{"maxLength":1000000,"description":"string or null passthrough, default null (handler-enforced)"},"source_path":{"maxLength":1000000,"description":"string or null passthrough, default null (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "latest".to_string(),
                description: "Latest gap workflow by mtime".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["candidates"],"properties":{"candidates":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["path","mtime"],"properties":{"path":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity, no control/invisible characters (handler-enforced)"},"mtime":{"type":"number","description":"finite, integers within 2^53 exact range (handler-enforced)"}}}},"source_dir":{"type":"string","maxLength":1000000,"description":"default empty (handler-enforced)"}}}),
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
