//! ref-pheromone (codon `pm`) — exact port of
//! remote-migrations/diogenes/ALGOS/pheromone.py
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
/// Wave103: canonical identity (<=4096 chars, no control/invisible/bidi).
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
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 would round silently through f64; refuse them.
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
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
fn identity(s: &str, what: &str) -> Result<(), OrganelleError> {
    // Wave103: canonical identity; bidi/invisible lookalikes
    // were distinct surfaces beside the plain name.
    if !canonical(s) {
        return Err(err(format!(
            "{what} must be a non-blank unpadded string of at most 4096 chars"
        )));
    }
    Ok(())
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
    // Wave139: missing vs null vs mistyped distinct.
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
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

const MAX_DB_ROWS: i64 = 1000;
fn clamp_limit(limit: i64) -> i64 {
    limit.clamp(1, MAX_DB_ROWS)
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
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "clamp_limit" => {
            check_fields(input, &["limit"])?;
            let limit_v = field(input, "limit")?;
            let limit = limit_v
                .as_i64()
                .ok_or_else(|| err(format!("limit: expected integer, got {}", shape(limit_v))))?;
            Ok(serde_json::json!({"limit": clamp_limit(limit)}))
        }
        "decay" => {
            check_fields(input, &["rows", "limit"])?;
            let limit = clamp_limit(match input.get("limit") {
                None => 20,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("limit: expected integer, got {}", shape(v))))?,
            });
            let rows_v = field(input, "rows")?;
            let rows_in = rows_v
                .as_array()
                .ok_or_else(|| err(format!("rows: expected array, got {}", shape(rows_v))))?;
            cap_len(rows_in.len(), "rows")?;
            let mut rows = Vec::new();
            for (ri, r) in rows_in.iter().take(limit as usize).enumerate() {
                if !r.is_object() {
                    return Err(err(format!(
                        "rows[{ri}]: expected object, got {}",
                        shape(r)
                    )));
                }
                if serde_json::to_string(r).map_or(true, |s| s.len() > 4096) {
                    return Err(err("row payload exceeds 4096 cap"));
                }
                let hours = num(r, "age_hours").map_err(|e| {
                    OrganelleError::new("rejected", format!("rows[{ri}].{}", e.message))
                })?;
                if hours < 0.0 {
                    return Err(err("age_hours must be >= 0"));
                }
                let half_seconds = num(r, "half_life_seconds").map_err(|e| {
                    OrganelleError::new("rejected", format!("rows[{ri}].{}", e.message))
                })?;
                if half_seconds <= 0.0 {
                    return Err(err("half_life_seconds must be > 0"));
                }
                let signal = num(r, "signal_value").map_err(|e| {
                    OrganelleError::new("rejected", format!("rows[{ri}].{}", e.message))
                })?;
                if signal < 0.0 {
                    return Err(err("signal_value must be >= 0"));
                }
                // Wave103: 0.5^ratio underflows (subnormal/0) for
                // large ratio while signal*0.5^ratio is still
                // representable; log-domain fallback in that regime.
                let ratio = hours / (half_seconds / 3600.0);
                let factor = 0.5f64.powf(ratio);
                let decayed = if factor < f64::MIN_POSITIVE && signal > 1.0 {
                    (signal.ln() - ratio * std::f64::consts::LN_2).exp()
                } else {
                    signal * factor
                } + 0.0;
                if !decayed.is_finite() {
                    return Err(err("decayed_value overflowed to non-finite"));
                }
                let mut row = r.clone();
                row["decayed_value"] = serde_json::json!(decayed);
                rows.push(row);
            }
            Ok(serde_json::json!({"action": "decay", "status": "PASS",
                "rows_seen": rows.len(), "rows_updated": rows.len(), "rows": rows,
                "graph_writes_performed": false}))
        }
        "signal_report" => {
            check_fields(
                input,
                &[
                    "surface_key",
                    "execute",
                    "signal_kind",
                    "signal_value",
                    "pheromone_uuid",
                ],
            )?;
            let surface_key = text_of(input, "surface_key")?;
            identity(&surface_key, "surface_key")?;
            let execute = match input.get("execute") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err(format!("execute: expected boolean, got {}", shape(v))))?,
            };
            let signal_kind = match input.get("signal_kind") {
                None => "used".to_string(),
                Some(v) => {
                    let s = v.as_str().ok_or_else(|| {
                        err(format!("signal_kind: expected string, got {}", shape(v)))
                    })?;
                    identity(s, "signal_kind")?;
                    s.to_string()
                }
            };
            let signal_value = num_or(input, "signal_value", 1.0)? + 0.0;
            if signal_value < 0.0 {
                return Err(err("signal_value must be >= 0"));
            }
            let pheromone_uuid = match input.get("pheromone_uuid") {
                None | Some(Value::Null) => Value::Null,
                Some(v) => {
                    let s = v.as_str().ok_or_else(|| {
                        err(format!(
                            "pheromone_uuid: expected string or null, got {}",
                            shape(v)
                        ))
                    })?;
                    identity(s, "pheromone_uuid")?;
                    Value::String(s.to_string())
                }
            };
            Ok(serde_json::json!({
                "action": "signal",
                "execute_performed": execute,
                "db_writes_performed": false, "graph_writes_performed": false,
                "surface_key": surface_key,
                "signal_kind": signal_kind,
                "signal_value": signal_value,
                "pheromone_uuid": pheromone_uuid,
                "status": "PASS"}))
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
        name: "pheromone".to_string(),
        codon: "pm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference surface pheromone organelle (ALGOS pheromone.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "clamp_limit".to_string(),
                description: "Clamp row limit to [1, MAX_DB_ROWS=1000]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"limit":{"type":"integer","minimum":-9223372036854775808i64,"maximum":9223372036854775807i64}},"required":["limit"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decay".to_string(),
                description: "Half-life decay of supplied signal rows".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"rows":{"type":"array","maxItems":100000,"description":"handler-enforced: only first limit rows processed, row payload <=4096 bytes, extra fields pass through","items":{"type":"object","required":["age_hours","half_life_seconds","signal_value"],"properties":{"age_hours":{"type":"number","minimum":0},"half_life_seconds":{"type":"number","minimum":0,"description":"handler-enforced: > 0 exclusive"},"signal_value":{"type":"number","minimum":0}}}},"limit":{"type":"integer","minimum":-9223372036854775808i64,"maximum":9223372036854775807i64,"default":20,"description":"clamped to [1,1000]"}},"required":["rows"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "signal_report".to_string(),
                description: "Signal report shape (DB write rejected)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"surface_key":{"type":"string","minLength":1,"maxLength":4096},"execute":{"type":"boolean","default":false},"signal_kind":{"type":"string","minLength":1,"maxLength":4096,"default":"used"},"signal_value":{"type":"number","minimum":0,"default":1},"pheromone_uuid":{"minLength":1,"maxLength":4096,"description":"string or null; canonical identity when string"}},"required":["surface_key"]}),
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
