//! ref-endpoint-breaker (codon `eb`) — exact port of
//! remote-migrations/diogenes/ALGOS/endpoint_circuit_breaker.py
//! (batch6 lane S). ReadOnly, Proven.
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
fn unpadded(s: &str, what: &str) -> Result<(), OrganelleError> {
    // Timestamps are identities: bounded, no control characters.
    // Empty stays valid (absent-default parity).
    if s.trim() != s || s.chars().count() > 4096 || s.chars().any(invisible) {
        return Err(err(format!(
            "{what} must be unpadded, <= 4096 chars, no control characters"
        )));
    }
    Ok(())
}
fn identity(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s.trim() != s || s.chars().count() > 4096 || s.chars().any(invisible)
    {
        return Err(err(format!(
            "{what} must be non-blank unpadded, <= 4096 chars, no control characters"
        )));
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
    let a = v.as_array().ok_or_else(|| err("string array required"))?;
    if a.len() > 100_000 {
        return Err(err("string array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            x.as_str()
                .filter(|s| s.chars().count() <= 1_000_000)
                .map(String::from)
                .ok_or_else(|| err("string array required (each <= 1000000 chars)"))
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

fn endpoints() -> Vec<Value> {
    vec![
        serde_json::json!({"engine_id": "cpu_fairyfuse_ternary",
            "channel": "cpu_fairyfuse_ternary", "residency": "always_on",
            "runtime": "python_ctypes_mmap", "resource_class": "cpu_ram_mmap",
            "always_on": true, "endpoint": "ALGOS/ternary_router.py",
            "capabilities": ["semantic_stream", "fast_negative", "routing",
                             "telemetry", "mtime_fragility"],
            "outbound_state": "draft_only"}),
        serde_json::json!({"engine_id": "gpu_q4_deepseek",
            "channel": "gpu_q4_deepseek", "residency": "always_on",
            "runtime": "llama_cpp_q4_k_m", "resource_class": "gpu_vram_4gb",
            "always_on": true, "endpoint": "http://127.0.0.1:8080",
            "capabilities": ["synthesis", "cross_exam", "lora_hot_swap",
                             "abductive_validation", "context_reaper"],
            "outbound_state": "draft_only"}),
    ]
}
fn opt_i64(input: &Value, key: &str) -> Result<Option<i64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| err(format!("{key} must be an integer, got {}", shape(v)))),
    }
}
fn threshold_of(input: &Value) -> Result<Option<i64>, OrganelleError> {
    match opt_i64(input, "failure_threshold")? {
        Some(t) if t < 1 => Err(err("failure_threshold must be >= 1")),
        other => Ok(other),
    }
}
fn breaker_state(
    breaker: Option<&Value>,
    fallback_threshold: Option<i64>,
) -> Result<(i64, i64, bool, String), OrganelleError> {
    let empty = serde_json::json!({});
    let b = match breaker {
        None => &empty,
        Some(v) if v.is_object() => v,
        Some(v) => return Err(err(format!("breaker must be an object, got {}", shape(v)))),
    };
    check_fields_named(
        b,
        &[
            "failure_threshold",
            "failures",
            "open",
            "last_event_at",
            "allow",
        ],
        "breaker",
    )?;
    let threshold = threshold_of(b)?.or(fallback_threshold).unwrap_or(3);
    let failures = match opt_i64(b, "failures")? {
        Some(f) if f < 0 => return Err(err("failures must be >= 0")),
        Some(f) => f,
        None => 0,
    };
    let open = match b.get("open") {
        None => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("breaker.open must be a boolean, got {}", shape(v))))?,
    };
    let last = match b.get("last_event_at") {
        None => "",
        Some(v) => v.as_str().ok_or_else(|| {
            err(format!(
                "breaker.last_event_at must be a string, got {}",
                shape(v)
            ))
        })?,
    };
    unpadded(last, "breaker.last_event_at")?;
    // "allow" is emitted by record and round-trips back in; when
    // present it must agree with open.
    if let Some(v) = b.get("allow") {
        let allow = v
            .as_bool()
            .ok_or_else(|| err(format!("breaker.allow must be a boolean, got {}", shape(v))))?;
        if allow == open {
            return Err(err("breaker.allow must equal !open"));
        }
    }
    Ok((threshold, failures, open, last.into()))
}
fn breakers_map(input: &Value) -> Result<&serde_json::Map<String, Value>, OrganelleError> {
    // Borrowed: the map (arbitrary nested values) was cloned in full
    // before any validation on every op.
    static EMPTY: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    match input.get("breakers") {
        None => Ok(EMPTY.get_or_init(Default::default)),
        Some(v) => {
            let obj = v
                .as_object()
                .ok_or_else(|| err(format!("breakers must be an object, got {}", shape(v))))?;
            if obj.len() > 100_000 {
                return Err(err("breakers exceeds 100000 entries"));
            }
            Ok(obj)
        }
    }
}
fn event_at_of(input: &Value) -> Result<&str, OrganelleError> {
    match input.get("event_at") {
        None => Ok(""),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| err(format!("event_at must be a string, got {}", shape(v))))?;
            unpadded(s, "event_at")?;
            Ok(s)
        }
    }
}
fn record(input: &Value, key: &str, success: bool) -> Result<Value, OrganelleError> {
    let (threshold, failures, was_open, _last) =
        breaker_state(input.get(key), threshold_of(input)?)?;
    let event_at = event_at_of(input)?;
    let (failures, open) = if success {
        (0, false)
    } else {
        let f = failures
            .checked_add(1)
            .ok_or_else(|| err("failures overflow"))?;
        (f, was_open || f >= threshold) // failure must not close an open breaker
    };
    Ok(
        serde_json::json!({"failure_threshold": threshold, "failures": failures,
        "open": open,
        // source stamps now_z(); caller supplies event_at for parity
        "last_event_at": event_at,
        "allow": !open }),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "record" => check_fields(
            input,
            &["success", "breaker", "failure_threshold", "event_at"],
        )?,
        "pool_available" => check_fields(input, &["endpoints", "breakers", "failure_threshold"])?,
        "select" => check_fields(
            input,
            &[
                "breakers",
                "failure_threshold",
                "event_at",
                "record",
                "task_class",
                "require_vram",
                "prefer_cpu",
            ],
        )?,
        "plan" => check_fields(
            input,
            &[
                "breakers",
                "failure_threshold",
                "event_at",
                "record",
                "generated_at",
            ],
        )?,
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    }
    match op {
        "record" => {
            // Optionals first: mistyped event_at/threshold were masked
            // by a malformed breaker.
            event_at_of(input)?;
            threshold_of(input)?;
            record(
                input,
                "breaker",
                field(input, "success")?.as_bool().ok_or_else(|| {
                    err(format!(
                        "success must be a boolean, got {}",
                        shape(&input["success"])
                    ))
                })?,
            )
        }
        "pool_available" => {
            threshold_of(input)?;
            // Borrowed identity scan (total-char budget, no clones)
            // before converting the endpoint list.
            let raw = field(input, "endpoints")?.as_array().ok_or_else(|| {
                err(format!(
                    "endpoints must be an array, got {}",
                    shape(&input["endpoints"])
                ))
            })?;
            if raw.len() > 100_000 {
                return Err(err("string array exceeds 100000 entries"));
            }
            let mut total_chars = 0usize;
            let mut seen = std::collections::HashSet::new();
            for (i, v) in raw.iter().enumerate() {
                let e = v.as_str().ok_or_else(|| {
                    err(format!("endpoints[{i}] must be a string, got {}", shape(v)))
                })?;
                identity(e, "endpoint")?;
                total_chars += e.chars().count();
                if total_chars > 1_000_000 {
                    return Err(err("endpoint identity chars exceed 1000000 total"));
                }
                if !seen.insert(e) {
                    return Err(err("endpoints must be unique"));
                }
            }
            let breakers = breakers_map(input)?;
            for k in breakers.keys() {
                if !seen.contains(k.as_str()) {
                    return Err(err("breaker for unknown endpoint"));
                }
            }
            let mut available = Vec::new();
            for v in raw {
                let e = v.as_str().unwrap();
                let (t, f, open, _) = breaker_state(breakers.get(e), threshold_of(input)?)?;
                // Inconsistent state (failures at/over threshold, open
                // absent/false) is not fail-open available.
                if !open && f < t {
                    available.push(e.to_string());
                }
            }
            Ok(serde_json::json!({"available": available}))
        }
        "select" | "plan" => {
            // Optionals first: mistyped task_class/flags/generated_at
            // were masked by malformed breaker state.
            threshold_of(input)?;
            event_at_of(input)?;
            let task_opt = match input.get("task_class") {
                None => None,
                Some(v) => Some(v.as_str().ok_or_else(|| {
                    err(format!("task_class must be a string, got {}", shape(v)))
                })?),
            };
            if op == "select" {
                // Wave151: both flags true silently let require_vram win.
                if input.get("require_vram").and_then(|v| v.as_bool()) == Some(true)
                    && input.get("prefer_cpu").and_then(|v| v.as_bool()) == Some(true)
                {
                    return Err(err("require_vram and prefer_cpu contradict: not both true"));
                }
                for key in ["require_vram", "prefer_cpu"] {
                    if let Some(v) = input.get(key) {
                        v.as_bool().ok_or_else(|| {
                            err(format!("{key} must be a boolean, got {}", shape(v)))
                        })?;
                    }
                }
            }
            if op == "plan" {
                if let Some(v) = input.get("generated_at") {
                    let s = v.as_str().ok_or_else(|| {
                        err(format!("generated_at must be a string, got {}", shape(v)))
                    })?;
                    unpadded(s, "generated_at")?;
                }
            }
            let eps = endpoints();
            let known: Vec<&str> = eps
                .iter()
                .map(|e| e["engine_id"].as_str().unwrap())
                .collect();
            for k in breakers_map(input)?.keys() {
                if !known.contains(&k.as_str()) {
                    return Err(err("breaker for unknown engine_id"));
                }
            }
            // optional record applied first (composition of record+select)
            let mut state = input.clone();
            if let Some(rec) = input.get("record") {
                check_fields_named(rec, &["engine_id", "success"], "record")?;
                let id_v = rec
                    .get("engine_id")
                    .ok_or_else(|| err("record.engine_id: missing required field"))?;
                let id = id_v.as_str().ok_or_else(|| {
                    err(format!(
                        "record.engine_id must be a string, got {}",
                        shape(id_v)
                    ))
                })?;
                if !known.contains(&id) {
                    return Err(err("unknown engine_id"));
                }
                let success_v = rec
                    .get("success")
                    .ok_or_else(|| err("record.success: missing required field"))?;
                let success = success_v.as_bool().ok_or_else(|| {
                    err(format!(
                        "record.success must be a boolean, got {}",
                        shape(success_v)
                    ))
                })?;
                let breakers = breakers_map(input)?;
                let mut sub = serde_json::json!({
                    "breaker": breakers.get(id).cloned().unwrap_or_else(|| serde_json::json!({}))});
                if let Some(v) = input.get("failure_threshold") {
                    sub["failure_threshold"] = v.clone();
                }
                if let Some(v) = input.get("event_at") {
                    sub["event_at"] = v.clone();
                }
                let updated = record(&sub, "breaker", success)?;
                if state["breakers"].is_null() {
                    state["breakers"] = serde_json::json!({});
                }
                state["breakers"][id] = updated;
            }
            let breakers = breakers_map(&state)?;
            let mut available: Vec<Value> = Vec::new();
            for e in &eps {
                let id = e["engine_id"].as_str().unwrap();
                let (t, f, open, _) = breaker_state(breakers.get(id), threshold_of(input)?)?;
                if !open && f < t {
                    available.push(e.clone());
                }
            }
            if op == "plan" {
                let generated_at = match input.get("generated_at") {
                    None => "",
                    Some(v) => v.as_str().ok_or_else(|| {
                        err(format!("generated_at must be a string, got {}", shape(v)))
                    })?,
                };
                unpadded(generated_at, "generated_at")?;
                let mut ep_map = serde_json::Map::new();
                let mut br_map = serde_json::Map::new();
                for e in &eps {
                    let id = e["engine_id"].as_str().unwrap();
                    ep_map.insert(id.into(), e.clone());
                    let (t, f, o, last) = breaker_state(breakers.get(id), threshold_of(input)?)?;
                    let o = o || f >= t;
                    br_map.insert(
                        id.into(),
                        serde_json::json!({
                        "failure_threshold": t, "failures": f, "open": o,
                        "last_event_at": last, "allow": !o }),
                    );
                }
                return Ok(serde_json::json!({
                    "schema": "lucidota.dual_engine_endpoint_pool.v1",
                    "generated_at": generated_at,
                    "endpoints": Value::Object(ep_map),
                    "breakers": Value::Object(br_map),
                    "available": available.iter()
                        .map(|e| e["engine_id"].clone()).collect::<Vec<_>>(),
                    "outbound_state": "draft_only" }));
            }
            let has = |id: &str| {
                available
                    .iter()
                    .any(|e| e["engine_id"].as_str() == Some(id))
            };
            let task = task_opt.unwrap_or("semantic_stream");
            // Unknown task classes silently fell through to the CPU
            // endpoint; only declared endpoint capabilities are valid.
            const TASK_CLASSES: [&str; 10] = [
                "semantic_stream",
                "routing",
                "fast_negative",
                "telemetry",
                "mtime_fragility",
                "context_reaper",
                "synthesis",
                "cross_exam",
                "lora_hot_swap",
                "abductive_validation",
            ];
            if !TASK_CLASSES.contains(&task) {
                return Err(err("unknown task_class"));
            }
            let flag = |key: &str| -> Result<bool, OrganelleError> {
                match input.get(key) {
                    None => Ok(false),
                    Some(v) => v
                        .as_bool()
                        .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
                }
            };
            let chosen = if flag("require_vram")? && has("gpu_q4_deepseek") {
                "gpu_q4_deepseek"
            } else if flag("prefer_cpu")? && has("cpu_fairyfuse_ternary") {
                "cpu_fairyfuse_ternary"
            } else if [
                "synthesis",
                "cross_exam",
                "lora_hot_swap",
                "abductive_validation",
            ]
            .contains(&task)
                && has("gpu_q4_deepseek")
            {
                "gpu_q4_deepseek"
            } else if has("cpu_fairyfuse_ternary") {
                "cpu_fairyfuse_ternary"
            } else if has("gpu_q4_deepseek") {
                "gpu_q4_deepseek"
            } else {
                return Err(err("all dual-engine endpoints are circuit-open"));
            };
            Ok(serde_json::json!({"selected":
                eps.iter().find(|e| e["engine_id"].as_str() == Some(chosen))
                    .unwrap().clone(),
                // Absent breakers echoed as null; always an object.
                "breakers": if state["breakers"].is_object() {
                    state["breakers"].clone()
                } else {
                    serde_json::json!({})
                } }))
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
        name: "endpoint-breaker".to_string(),
        codon: "eb".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference endpoint circuit breaker organelle (ALGOS endpoint_circuit_breaker.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "record".to_string(),
                description: "Record success/failure on breaker state; failure_threshold integer >= 1; endpoints unique non-blank unpadded <=4096 no invisible/control; require_vram and prefer_cpu not both true; allow equals !open".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["success"],"properties":{"success":{"type":"boolean"},"breaker":{"type":"object","additionalProperties":false,"properties":{"failure_threshold":{"type":"integer","minimum":1},"failures":{"type":"integer","minimum":0},"open":{"type":"boolean"},"last_event_at":{"type":"string","maxLength":4096},"allow":{"type":"boolean"}}},"failure_threshold":{"type":"integer","minimum":1},"event_at":{"type":"string","maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "pool_available".to_string(),
                description: "Available endpoints from breaker states".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["endpoints"],"properties":{"endpoints":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"breakers":{"type":"object"},"failure_threshold":{"type":"integer","minimum":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "select".to_string(),
                description: "Dual-engine endpoint selection".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"breakers":{"type":"object"},"failure_threshold":{"type":"integer","minimum":1},"event_at":{"type":"string","maxLength":4096},"record":{"type":"object","additionalProperties":false,"required":["engine_id","success"],"properties":{"engine_id":{"type":"string","maxLength":4096},"success":{"type":"boolean"}}},"task_class":{"type":"string","maxLength":4096},"require_vram":{"type":"boolean"},"prefer_cpu":{"type":"boolean"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "plan".to_string(),
                description: "Dual-engine pool plan".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"breakers":{"type":"object"},"failure_threshold":{"type":"integer","minimum":1},"event_at":{"type":"string","maxLength":4096},"record":{"type":"object","additionalProperties":false,"required":["engine_id","success"],"properties":{"engine_id":{"type":"string","maxLength":4096},"success":{"type":"boolean"}}},"generated_at":{"type":"string","maxLength":4096}}}),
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
