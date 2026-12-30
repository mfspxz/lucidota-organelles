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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {k}")));
        }
    }
    Ok(())
}
fn unpadded(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim() != s || s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} must be unpadded and <= 1000000 chars")));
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
            .ok_or_else(|| err(format!("{key} must be an integer"))),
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
        Some(_) => return Err(err("breaker must be an object")),
    };
    check_fields(
        b,
        &[
            "failure_threshold",
            "failures",
            "open",
            "last_event_at",
            "allow",
        ],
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
            .ok_or_else(|| err("breaker.open must be a boolean"))?,
    };
    let last = match b.get("last_event_at") {
        None => "",
        Some(v) => v
            .as_str()
            .ok_or_else(|| err("breaker.last_event_at must be a string"))?,
    };
    unpadded(last, "breaker.last_event_at")?;
    // "allow" is emitted by record and round-trips back in; when
    // present it must agree with open.
    if let Some(v) = b.get("allow") {
        let allow = v
            .as_bool()
            .ok_or_else(|| err("breaker.allow must be a boolean"))?;
        if allow == open {
            return Err(err("breaker.allow must equal !open"));
        }
    }
    Ok((threshold, failures, open, last.into()))
}
fn breakers_map(input: &Value) -> Result<serde_json::Map<String, Value>, OrganelleError> {
    match input.get("breakers") {
        None => Ok(Default::default()),
        Some(v) => {
            let obj = v
                .as_object()
                .ok_or_else(|| err("breakers must be an object"))?;
            if obj.len() > 100_000 {
                return Err(err("breakers exceeds 100000 entries"));
            }
            Ok(obj.clone())
        }
    }
}
fn record(input: &Value, key: &str, success: bool) -> Result<Value, OrganelleError> {
    let (threshold, failures, _open, _last) = breaker_state(input.get(key), threshold_of(input)?)?;
    let event_at = match input.get("event_at") {
        None => "",
        Some(v) => v.as_str().ok_or_else(|| err("event_at must be a string"))?,
    };
    unpadded(event_at, "event_at")?;
    let (failures, open) = if success {
        (0, false)
    } else {
        let f = failures
            .checked_add(1)
            .ok_or_else(|| err("failures overflow"))?;
        (f, f >= threshold)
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
        _ => return Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
    match op {
        "record" => record(
            input,
            "breaker",
            input["success"]
                .as_bool()
                .ok_or_else(|| err("success required"))?,
        ),
        "pool_available" => {
            let eps = str_list(&input["endpoints"])?;
            let mut seen = std::collections::HashSet::new();
            for e in &eps {
                if e.trim().is_empty() || e.trim() != e || !seen.insert(e.clone()) {
                    return Err(err("endpoints must be unique non-blank unpadded strings"));
                }
            }
            let breakers = breakers_map(input)?;
            for k in breakers.keys() {
                if !seen.contains(k) {
                    return Err(err(format!("breaker for unknown endpoint {k}")));
                }
            }
            let mut available = Vec::new();
            for e in &eps {
                let (_, _, open, _) = breaker_state(breakers.get(e), threshold_of(input)?)?;
                if !open {
                    available.push(e.clone());
                }
            }
            Ok(serde_json::json!({"available": available}))
        }
        "select" | "plan" => {
            threshold_of(input)?;
            if let Some(v) = input.get("event_at") {
                let s = v.as_str().ok_or_else(|| err("event_at must be a string"))?;
                unpadded(s, "event_at")?;
            }
            let eps = endpoints();
            let known: Vec<&str> = eps
                .iter()
                .map(|e| e["engine_id"].as_str().unwrap())
                .collect();
            for k in breakers_map(input)?.keys() {
                if !known.contains(&k.as_str()) {
                    return Err(err(format!("breaker for unknown engine_id {k}")));
                }
            }
            // optional record applied first (composition of record+select)
            let mut state = input.clone();
            if let Some(rec) = input.get("record") {
                check_fields(rec, &["engine_id", "success"])?;
                let id = rec["engine_id"]
                    .as_str()
                    .ok_or_else(|| err("record.engine_id required"))?;
                if !known.contains(&id) {
                    return Err(err(format!("unknown engine_id {id}")));
                }
                let success = rec["success"]
                    .as_bool()
                    .ok_or_else(|| err("record.success required (boolean)"))?;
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
                let (_, _, open, _) = breaker_state(breakers.get(id), threshold_of(input)?)?;
                if !open {
                    available.push(e.clone());
                }
            }
            if op == "plan" {
                let generated_at = match input.get("generated_at") {
                    None => "",
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| err("generated_at must be a string"))?,
                };
                unpadded(generated_at, "generated_at")?;
                let mut ep_map = serde_json::Map::new();
                let mut br_map = serde_json::Map::new();
                for e in &eps {
                    let id = e["engine_id"].as_str().unwrap();
                    ep_map.insert(id.into(), e.clone());
                    let (t, f, o, last) = breaker_state(breakers.get(id), threshold_of(input)?)?;
                    br_map.insert(
                        id.into(),
                        serde_json::json!({
                        "failure_threshold": t, "failures": f, "open": o,
                        "last_event_at": last }),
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
            let task = match input.get("task_class") {
                None => "semantic_stream",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err("task_class must be a string"))?,
            };
            // Unknown task classes silently fell through to the CPU
            // endpoint; only declared endpoint capabilities are valid.
            const TASK_CLASSES: [&str; 9] = [
                "semantic_stream",
                "routing",
                "fast_negative",
                "telemetry",
                "mtime_fragility",
                "synthesis",
                "cross_exam",
                "lora_hot_swap",
                "abductive_validation",
            ];
            if !TASK_CLASSES.contains(&task) {
                return Err(err(format!("unknown task_class {task}")));
            }
            let flag = |key: &str| -> Result<bool, OrganelleError> {
                match input.get(key) {
                    None => Ok(false),
                    Some(v) => v
                        .as_bool()
                        .ok_or_else(|| err(format!("{key} must be a boolean"))),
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
                "breakers": state["breakers"] }))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                description: "Record success/failure on breaker state".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["success"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "pool_available".to_string(),
                description: "Available endpoints from breaker states".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["endpoints"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "select".to_string(),
                description: "Dual-engine endpoint selection".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "plan".to_string(),
                description: "Dual-engine pool plan".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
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
