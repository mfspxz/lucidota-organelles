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
        .map(|r| f64_list(r))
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
fn breaker_state(input: &Value, key: &str) -> (i64, i64, bool, String) {
    let b = &input[key];
    (
        b["failure_threshold"]
            .as_i64()
            .unwrap_or_else(|| input["failure_threshold"].as_i64().unwrap_or(3)),
        b["failures"].as_i64().unwrap_or(0),
        b["open"].as_bool().unwrap_or(false),
        b["last_event_at"].as_str().unwrap_or("").into(),
    )
}
fn record(input: &Value, key: &str, success: bool) -> Value {
    let (threshold, failures, _open, _last) = breaker_state(input, key);
    let (failures, open) = if success {
        (0, false)
    } else {
        let f = failures + 1;
        (f, f >= threshold)
    };
    serde_json::json!({"failure_threshold": threshold, "failures": failures,
        "open": open,
        // source stamps now_z(); caller supplies event_at for parity
        "last_event_at": input["event_at"].as_str().unwrap_or(""),
        "allow": !open })
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "record" => Ok(record(
            input,
            "breaker",
            input["success"]
                .as_bool()
                .ok_or_else(|| err("success required"))?,
        )),
        "pool_available" => {
            let eps = str_list(&input["endpoints"])?;
            let available: Vec<String> = eps
                .iter()
                .filter(|e| {
                    !input["breakers"][e.as_str()]["open"]
                        .as_bool()
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            Ok(serde_json::json!({"available": available}))
        }
        "select" | "plan" => {
            // optional record applied first (composition of record+select)
            let mut state = input.clone();
            if let Some(rec) = input.get("record") {
                let id = rec["engine_id"]
                    .as_str()
                    .ok_or_else(|| err("record.engine_id required"))?;
                let mut sub = serde_json::json!({
                    "breaker": input["breakers"][id],
                    "failure_threshold": input["failure_threshold"],
                    "event_at": input["event_at"] });
                if sub["breaker"].is_null() {
                    sub["breaker"] = serde_json::json!({});
                }
                let updated = record(&sub, "breaker", rec["success"].as_bool().unwrap_or(false));
                if state["breakers"].is_null() {
                    state["breakers"] = serde_json::json!({});
                }
                state["breakers"][id] = updated;
            }
            let eps = endpoints();
            let available: Vec<Value> = eps
                .iter()
                .filter(|e| {
                    !state["breakers"][e["engine_id"].as_str().unwrap()]["open"]
                        .as_bool()
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if op == "plan" {
                let mut ep_map = serde_json::Map::new();
                let mut br_map = serde_json::Map::new();
                for e in &eps {
                    let id = e["engine_id"].as_str().unwrap();
                    ep_map.insert(id.into(), e.clone());
                    let (t, f, o, last) = breaker_state(&state["breakers"], id);
                    br_map.insert(
                        id.into(),
                        serde_json::json!({
                        "failure_threshold": t, "failures": f, "open": o,
                        "last_event_at": last }),
                    );
                }
                return Ok(serde_json::json!({
                    "schema": "lucidota.dual_engine_endpoint_pool.v1",
                    "generated_at": input["generated_at"].as_str().unwrap_or(""),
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
            let task = input["task_class"].as_str().unwrap_or("semantic_stream");
            let chosen = if input["require_vram"].as_bool().unwrap_or(false)
                && has("gpu_q4_deepseek")
            {
                "gpu_q4_deepseek"
            } else if input["prefer_cpu"].as_bool().unwrap_or(false) && has("cpu_fairyfuse_ternary")
            {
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
        _ => Err(err(format!("unknown op {op}"))),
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
