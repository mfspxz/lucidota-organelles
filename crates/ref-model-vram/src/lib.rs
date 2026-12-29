//! ref-model-vram (codon `vm`) — port of remote-migrations/diogenes/ALGOS/model_vram_scheduler.py (batch10 lane AB). ReadOnly, Proven.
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

fn pint(v: &Value, d: i64) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(d)
}
fn has_mtime(p: &Value, s: &Value) -> bool {
    let check = |v: &Value| -> bool {
        match v {
            Value::String(t) => t.contains("mtime_snapshot"),
            Value::Array(a) => a.iter().any(|x| {
                x.as_str()
                    .map(|t| t.contains("mtime_snapshot"))
                    .unwrap_or(false)
            }),
            _ => false,
        }
    };
    ["tags", "tag", "labels"]
        .iter()
        .any(|k| check(&p[k]) || check(&s[k]))
}
fn ceiling(p: &Value, s: &Value) -> i64 {
    if has_mtime(p, s) {
        256
    } else {
        512
    }
}
fn select(p: &Value, s: &Value, manifests: &[Value]) -> Vec<Value> {
    let mut requested: Vec<String> = Vec::new();
    for k in ["adapter_id", "lora_adapter_id"] {
        if let Some(v) = p[k].as_str() {
            requested.push(v.into());
        }
    }
    for k in ["adapter_ids", "lora_adapter_ids", "lora_adapters"] {
        match &p[k] {
            Value::String(t) => requested.extend(
                t.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty()),
            ),
            Value::Array(a) => {
                requested.extend(a.iter().filter_map(|x| x.as_str().map(String::from)))
            }
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut selected = Vec::new();
    for id in requested {
        if seen.insert(id.clone()) {
            selected.push(manifests.iter().find(|m|m["adapter_id"].as_str()==Some(&id)).cloned()
   .unwrap_or_else(||serde_json::json!({"adapter_id":id,"status":"requested_missing_manifest"})));
        }
    }
    if let Some(sha) = s["digest"]
        .as_str()
        .or_else(|| p["source_sha256"].as_str())
        .or_else(|| p["sha256"].as_str())
    {
        for m in manifests {
            if m["source_sha256"].as_str() == Some(sha)
                && !selected.iter().any(|x| x["adapter_id"] == m["adapter_id"])
            {
                selected.push(m.clone());
            }
        }
    }
    selected
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let p = &input["payload"];
    let s = &input["state"];
    let manifests: Vec<Value> = input["manifests"].as_array().cloned().unwrap_or_default();
    match op {
        "token_ceiling" => Ok(serde_json::json!({"ceiling":ceiling(p,s)})),
        "select_adapters" => Ok(serde_json::json!({"adapters":select(p,s,&manifests)})),
        "dual_engine" => {
            let budget = pint(&p["budget_vram_mb"], 4096).min(
                if p["gpu_total_mb"].as_i64().unwrap_or(0) > 0 {
                    p["gpu_total_mb"].as_i64().unwrap()
                } else {
                    4096
                },
            );
            let resident = 1250 + 1200;
            let headroom = (budget - resident - 512).max(0);
            Ok(
                serde_json::json!({"schema":"lucidota.dual_engine_residency_plan.v1","advisory_only":true,
   "decision":if resident<=budget{"allow"}else{"defer"},"budget_mb":budget,
   "estimated_resident_mb":resident,"adapter_headroom_mb":headroom,
   "can_hot_swap_q4_lora":headroom>0,"lora_context_token_ceiling":ceiling(p,s),
   "outbound_state":"draft_only"}),
            )
        }
        "plan" => {
            let budget = pint(&p["budget_vram_mb"], 4096);
            let reserve = pint(&p["vram_reserve_mb"], 768);
            let base_id = p["model_id"]
                .as_str()
                .or_else(|| p["base_model_id"].as_str())
                .unwrap_or("deepseek-1.5b-indy_reads-reads")
                .to_string();
            let base_mb = pint(&p["base_model_vram_mb"], 1800);
            let emb_mb = pint(&p["embedding_model_vram_mb"], 384);
            let emb_req = p["embedding_requested"].as_bool().unwrap_or(false)
                || p["dynamic_embedding"].as_bool().unwrap_or(false)
                || p["embedding_flash"].as_bool().unwrap_or(false);
            let gpu_total = p["gpu_total_mb"].as_i64();
            let gpu_free = p["gpu_free_mb"].as_i64();
            let eff = match gpu_total {
                Some(t) if t > 0 => budget.min(t),
                _ => budget,
            };
            let max_res = (eff - reserve).max(0);
            let alloc = (match gpu_free {
                Some(f) => eff.min(f),
                None => eff,
            } - reserve)
                .max(0);
            let mut slots = Vec::new();
            let mut used = 0i64;
            let base_action = if base_mb > max_res {
                "reject_slot"
            } else if base_mb <= alloc {
                "load_model"
            } else {
                "defer_model"
            };
            if base_action == "load_model" {
                used += base_mb;
            }
            slots.push(
                serde_json::json!({"action":base_action,"artifact_id":base_id,
   "artifact_kind":"base_model","estimated_mb":base_mb}),
            );
            let mut remaining = (alloc - used).max(0);
            for m in select(p, s, &manifests) {
                let id = m["adapter_id"]
                    .as_str()
                    .unwrap_or("unknown_adapter")
                    .to_string();
                let mb = pint(&m["expected_vram_mb"], 128);
                let ready = m["hot_swap_ready"].as_bool().unwrap_or(false)
                    || m["adapter_gguf_paths"]
                        .as_array()
                        .map(|a| !a.is_empty())
                        .unwrap_or(false);
                let action = if !ready {
                    "defer_adapter"
                } else if mb > max_res || base_mb + mb > max_res {
                    "reject_slot"
                } else if mb <= remaining && base_action == "load_model" {
                    "attach_adapter"
                } else {
                    "defer_adapter"
                };
                if action == "attach_adapter" {
                    remaining -= mb;
                    used += mb;
                }
                slots.push(serde_json::json!({"action":action,"artifact_id":id,
    "artifact_kind":"lora_adapter","estimated_mb":mb}));
            }
            if emb_req {
                slots.push(serde_json::json!({
   "action":if emb_mb<=max_res{"flash_embedding_then_evict"}else{"reject_slot"},
   "artifact_id":p["embedding_model"].as_str().unwrap_or("embedding-mini"),
   "artifact_kind":"embedding_model","estimated_mb":emb_mb}));
            }
            let decision = if slots
                .iter()
                .any(|x| x["action"].as_str() == Some("reject_slot"))
            {
                "reject"
            } else if slots.iter().any(|x| {
                x["action"]
                    .as_str()
                    .map(|a| a.starts_with("defer"))
                    .unwrap_or(false)
            }) {
                "defer"
            } else {
                "allow"
            };
            Ok(
                serde_json::json!({"schema":"lucidota.model_vram_lora_preemption_plan.v1",
   "advisory_only":true,"decision":decision,"budget_vram_mb":budget,
   "effective_budget_mb":eff,"reserve_mb":reserve,"allocatable_now_mb":alloc,
   "estimated_resident_mb":used,"headroom_after_attached_mb":max_res-used,
   "slots":slots,"lora_context_token_ceiling":ceiling(p,s)}),
            )
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "model-vram".to_string(),
        codon: "vm".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference model VRAM LoRA preemption planner kernels (model_vram_scheduler.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "plan".to_string(),
                description: "VRAM slot plan allow/defer/reject (GPU caller-supplied)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["payload"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "dual_engine".to_string(),
                description: "Dual-engine residency envelope".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["payload"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "select_adapters".to_string(),
                description: "Select adapters from caller-supplied manifests".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["payload", "manifests"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "token_ceiling".to_string(),
                description: "LoRA context token ceiling".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["payload"]}),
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
