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

/// Wave153: extended invisible set (variation selectors incl.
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
/// Wave153: name the actual JSON shape; missing vs null vs mistyped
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

// Wave14: malformed fields used to silently default (pint), drop
// (filter_map adapter ids), or inflate headroom (negative MB). Absent
// fields keep their documented defaults; present-but-malformed is Err.
// Integer strings remain accepted (upstream int() coercion); floats,
// bools, nulls, negatives, and absurd magnitudes are rejected.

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
fn clean_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s
}
fn identity_ok(s: &str) -> bool {
    clean_str(s) && s.chars().count() <= 4096 && !s.chars().any(is_invisible)
}
const MAX_MB: i64 = 1_000_000_000_000;
fn pint(v: &Value, d: i64) -> Result<i64, OrganelleError> {
    pint_named(v, d, "MB value")
}
fn pint_named(v: &Value, d: i64, key: &str) -> Result<i64, OrganelleError> {
    let _ = d;
    let n = match v.as_i64() {
        Some(n) => n,
        None => match v.as_str().and_then(|t| {
            // Canonical integer string only: no padding, sign, or leading zeros.
            if t.is_empty()
                || !t.bytes().all(|b| b.is_ascii_digit())
                || (t.len() > 1 && t.starts_with('0'))
            {
                None
            } else {
                t.parse::<i64>().ok()
            }
        }) {
            Some(n) => n,
            None => {
                return Err(err(format!(
                    "{key} must be an integer MB value, got {}",
                    shape(v)
                )))
            }
        },
    };
    if !(0..=MAX_MB).contains(&n) {
        return Err(err(format!("{key} MB value out of range")));
    }
    Ok(n)
}
fn pint_field(p: &Value, key: &str, d: i64) -> Result<i64, OrganelleError> {
    match p.get(key) {
        None => Ok(d),
        Some(v) => pint_named(v, d, key),
    }
}
fn bool_field(p: &Value, key: &str) -> Result<bool, OrganelleError> {
    match p.get(key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}
fn str_field(p: &Value, key: &str) -> Result<Option<String>, OrganelleError> {
    match p.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .filter(|t| identity_ok(t))
            .map(|t| Some(t.to_string()))
            .ok_or_else(|| {
                err(format!(
                    "{key} must be a non-blank unpadded string, no invisible/control, got {}",
                    shape(v)
                ))
            }),
    }
}
fn has_mtime(p: &Value, s: &Value) -> Result<bool, OrganelleError> {
    let mut found = false;
    let (mut entries, mut chars) = (0usize, 0usize);
    for src in [p, s] {
        for k in ["tags", "tag", "labels"] {
            match src.get(k) {
                None => {}
                Some(Value::String(t)) => {
                    entries += 1;
                    chars += t.chars().count();
                    if t.chars().count() > 4096 || t.chars().any(|c| c.is_control()) {
                        return Err(err(format!("{k} exceeds 4096 chars or contains controls")));
                    }
                    found |= t.contains("mtime_snapshot");
                }
                Some(Value::Array(a)) => {
                    entries += a.len();
                    if entries > 100_000 {
                        return Err(err("tags exceed 100000 entries"));
                    }
                    for x in a {
                        let t = x
                            .as_str()
                            .ok_or_else(|| err(format!("{k} must contain strings")))?;
                        chars += t.chars().count();
                        if t.chars().count() > 4096 || t.chars().any(|c| c.is_control()) {
                            return Err(err(format!(
                                "{k} exceeds 4096 chars or contains controls"
                            )));
                        }
                        found |= t.contains("mtime_snapshot");
                    }
                }
                Some(_) => return Err(err(format!("{k} must be a string or string array"))),
            }
            if chars > 1_000_000 {
                return Err(err("tags exceed 1000000 total chars"));
            }
        }
    }
    Ok(found)
}
fn ceiling(p: &Value, s: &Value) -> Result<i64, OrganelleError> {
    Ok(if has_mtime(p, s)? { 256 } else { 512 })
}
fn validate_manifests(manifests: &[Value]) -> Result<(), OrganelleError> {
    if manifests.len() > 100_000 {
        return Err(err("manifests exceeds 100000"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut seen_sha = std::collections::HashSet::new();
    let (mut total_chars, mut total_paths) = (0usize, 0usize);
    for (mi, m) in manifests.iter().enumerate() {
        let obj = m.as_object().ok_or_else(|| {
            err(format!(
                "manifests[{mi}] must be an object, got {}",
                shape(m)
            ))
        })?;
        check_fields(
            m,
            &[
                "adapter_id",
                "expected_vram_mb",
                "hot_swap_ready",
                "adapter_gguf_paths",
                "source_sha256",
            ],
        )?;
        let id_v = obj
            .get("adapter_id")
            .ok_or_else(|| err("adapter_id: missing required field"))?;
        let id = id_v.as_str().filter(|t| identity_ok(t)).ok_or_else(|| {
            err(format!(
                "adapter_id must be a non-blank unpadded string, no invisible/control, got {}",
                shape(id_v)
            ))
        })?;
        total_chars += id.chars().count();
        if !seen.insert(id.to_string()) {
            return Err(err("duplicate manifest adapter_id"));
        }
        if let Some(v) = obj.get("expected_vram_mb") {
            pint_named(v, 128, "expected_vram_mb")?;
        }
        if let Some(v) = obj.get("hot_swap_ready") {
            v.as_bool()
                .ok_or_else(|| err("hot_swap_ready must be a boolean"))?;
        }
        if let Some(v) = obj.get("adapter_gguf_paths") {
            let a = v
                .as_array()
                .ok_or_else(|| err("adapter_gguf_paths must be an array"))?;
            if a.len() > 100_000 {
                return Err(err("adapter_gguf_paths exceeds 100000"));
            }
            total_paths += a.len();
            if total_paths > 100_000 {
                return Err(err("adapter_gguf_paths total exceeds 100000"));
            }
            for x in a {
                if let Some(s) = x.as_str() {
                    total_chars += s.chars().count();
                }
            }
            let mut seen_paths = std::collections::HashSet::new();
            if a.iter().any(|x| {
                x.as_str().is_none_or(|t| !identity_ok(t))
                    || !seen_paths.insert(x.as_str().unwrap_or(""))
            }) {
                return Err(err(
                    "adapter_gguf_paths must contain unique non-blank unpadded strings",
                ));
            }
        }
        if let Some(v) = obj.get("source_sha256") {
            let sha = v
                .as_str()
                .filter(|t| identity_ok(t))
                .ok_or_else(|| err("source_sha256 must be a non-blank unpadded string"))?;
            total_chars += sha.chars().count();
            if !seen_sha.insert(sha.to_string()) {
                return Err(err("duplicate manifest source_sha256"));
            }
        }
        if total_chars > 1_000_000 {
            return Err(err("manifest identities exceed 1000000 total chars"));
        }
    }
    Ok(())
}
fn requested_ids(p: &Value) -> Result<Vec<String>, OrganelleError> {
    // Borrowed entry cap before validating/cloning any requested id.
    let mut entries = 0usize;
    for k in ["adapter_ids", "lora_adapter_ids", "lora_adapters"] {
        match p.get(k) {
            Some(Value::Array(a)) => entries += a.len(),
            Some(Value::String(t)) => entries += t.matches(',').count() + 1,
            _ => {}
        }
    }
    if entries > 100_000 {
        return Err(err("requested adapters exceeds 100000"));
    }
    let mut requested: Vec<String> = Vec::new();
    for k in ["adapter_id", "lora_adapter_id"] {
        if let Some(v) = str_field(p, k)? {
            requested.push(v);
        }
    }
    for k in ["adapter_ids", "lora_adapter_ids", "lora_adapters"] {
        match p.get(k) {
            None => {}
            Some(Value::String(t)) => {
                let parts: Vec<String> = t
                    .split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
                if parts.is_empty() {
                    return Err(err(format!("{k} contains no adapter ids")));
                }
                if parts.iter().any(|x| !identity_ok(x)) {
                    return Err(err(format!("{k} must contain non-blank unpadded strings")));
                }
                requested.extend(parts);
            }
            Some(Value::Array(a)) => {
                for x in a {
                    let id = x.as_str().filter(|t| identity_ok(t)).ok_or_else(|| {
                        err(format!("{k} must contain non-blank unpadded strings"))
                    })?;
                    requested.push(id.to_string());
                }
            }
            Some(_) => return Err(err(format!("{k} must be a string or string array"))),
        }
    }
    if requested.len() > 100_000 {
        return Err(err("requested adapters exceeds 100000"));
    }
    if requested.iter().map(|x| x.chars().count()).sum::<usize>() > 1_000_000 {
        return Err(err("requested adapters exceed 1000000 total chars"));
    }
    Ok(requested)
}
fn select(p: &Value, s: &Value, manifests: &[Value]) -> Result<Vec<Value>, OrganelleError> {
    let requested = requested_ids(p)?;
    // Indexed lookups: per-request linear scans were quadratic.
    let by_id: std::collections::HashMap<&str, &Value> = manifests
        .iter()
        .filter_map(|m| m["adapter_id"].as_str().map(|id| (id, m)))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut selected = Vec::new();
    let mut selected_ids = std::collections::HashSet::new();
    for id in requested {
        if seen.insert(id.clone()) {
            selected_ids.insert(id.clone());
            selected.push(
                by_id
                    .get(id.as_str())
                    .map(|m| (*m).clone())
                    .unwrap_or_else(|| {
                        serde_json::json!(
                    {"adapter_id": id, "status": "requested_missing_manifest"})
                    }),
            );
        }
    }
    // Validate all present sha fields even when shadowed by an earlier one.
    let digest = str_field(s, "digest")?;
    let source_sha = str_field(p, "source_sha256")?;
    let sha256 = str_field(p, "sha256")?;
    let sha = digest.or(source_sha).or(sha256);
    if let Some(sha) = sha {
        for m in manifests {
            if m["source_sha256"].as_str() == Some(&sha)
                && m["adapter_id"]
                    .as_str()
                    .is_none_or(|id| !selected_ids.contains(id))
            {
                selected.push(m.clone());
            }
        }
    }
    Ok(selected)
}
fn validate_payload_scalars(op: &str, p: &Value, s: &Value) -> Result<(), OrganelleError> {
    // Payload/state scalars first: malformed manifests must not mask them.
    match op {
        "token_ceiling" => {
            ceiling(p, s)?;
        }
        "select_adapters" => {
            requested_ids(p)?;
            str_field(s, "digest")?;
            str_field(p, "source_sha256")?;
            str_field(p, "sha256")?;
        }
        "dual_engine" => {
            pint_field(p, "gpu_total_mb", 0)?;
            pint_field(p, "budget_vram_mb", 4096)?;
            ceiling(p, s)?;
        }
        _ => {
            pint_field(p, "budget_vram_mb", 4096)?;
            pint_field(p, "vram_reserve_mb", 768)?;
            str_field(p, "model_id")?;
            str_field(p, "base_model_id")?;
            str_field(p, "embedding_model")?;
            pint_field(p, "base_model_vram_mb", 1800)?;
            pint_field(p, "embedding_model_vram_mb", 384)?;
            bool_field(p, "embedding_requested")?;
            bool_field(p, "dynamic_embedding")?;
            bool_field(p, "embedding_flash")?;
            pint_field(p, "gpu_total_mb", 0)?;
            if let Some(v) = p.get("gpu_free_mb") {
                pint(v, 0)?;
            }
            requested_ids(p)?;
            str_field(s, "digest")?;
            str_field(p, "source_sha256")?;
            str_field(p, "sha256")?;
            ceiling(p, s)?;
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    if !matches!(
        op,
        "plan" | "dual_engine" | "select_adapters" | "token_ceiling"
    ) {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    check_fields(input, &["payload", "state", "manifests"])?;
    let p_v = field(input, "payload")?;
    let p = p_v
        .as_object()
        .map(|_| p_v)
        .ok_or_else(|| err(format!("payload must be an object, got {}", shape(p_v))))?;
    let empty = Value::Object(Default::default());
    let s = match input.get("state") {
        None => &empty,
        Some(v) if v.is_object() => v,
        Some(v) => return Err(err(format!("state must be an object, got {}", shape(v)))),
    };
    let empty_manifests: Vec<Value> = Vec::new();
    let manifests: &[Value] = match input.get("manifests") {
        None => {
            if op == "select_adapters" {
                return Err(err("manifests: missing required field"));
            }
            &empty_manifests
        }
        Some(v) => v
            .as_array()
            .ok_or_else(|| err(format!("manifests must be an array, got {}", shape(v))))?,
    };
    let (payload_fields, state_fields): (&[&str], &[&str]) = match op {
        "token_ceiling" => (&["tags", "tag", "labels"], &["tags", "tag", "labels"]),
        "select_adapters" => (
            &[
                "adapter_id",
                "lora_adapter_id",
                "adapter_ids",
                "lora_adapter_ids",
                "lora_adapters",
                "source_sha256",
                "sha256",
            ],
            &["digest"],
        ),
        "dual_engine" => (
            &["budget_vram_mb", "gpu_total_mb", "tags", "tag", "labels"],
            &["tags", "tag", "labels"],
        ),
        _ => (
            &[
                "budget_vram_mb",
                "vram_reserve_mb",
                "model_id",
                "base_model_id",
                "base_model_vram_mb",
                "embedding_model_vram_mb",
                "embedding_requested",
                "dynamic_embedding",
                "embedding_flash",
                "gpu_total_mb",
                "gpu_free_mb",
                "embedding_model",
                "adapter_id",
                "lora_adapter_id",
                "adapter_ids",
                "lora_adapter_ids",
                "lora_adapters",
                "source_sha256",
                "sha256",
                "tags",
                "tag",
                "labels",
            ],
            &["tags", "tag", "labels", "digest"],
        ),
    };
    check_fields(p, payload_fields)?;
    check_fields(s, state_fields)?;
    validate_payload_scalars(op, p, s)?;
    validate_manifests(manifests)?;
    match op {
        "token_ceiling" => Ok(serde_json::json!({"ceiling": ceiling(p, s)?})),
        "select_adapters" => Ok(serde_json::json!(
            {"adapters": select(p, s, manifests)?})),
        "dual_engine" => {
            let gpu_total = pint_field(p, "gpu_total_mb", 0)?;
            // Wave153: explicit budget >4096 was silently capped to
            // 4096 when gpu_total_mb was absent (plan honors it).
            let budget_raw = pint_field(p, "budget_vram_mb", 4096)?;
            let budget = if gpu_total > 0 {
                budget_raw.min(gpu_total)
            } else {
                budget_raw
            };
            let resident = 1250 + 1200;
            let headroom = (budget - resident - 512).max(0);
            Ok(serde_json::json!({
                "schema": "lucidota.dual_engine_residency_plan.v1",
                "advisory_only": true,
                "decision": if resident <= budget { "allow" } else { "defer" },
                "budget_mb": budget, "estimated_resident_mb": resident,
                "adapter_headroom_mb": headroom,
                "can_hot_swap_q4_lora": headroom > 0,
                "lora_context_token_ceiling": ceiling(p, s)?,
                "outbound_state": "draft_only"}))
        }
        "plan" => {
            let budget = pint_field(p, "budget_vram_mb", 4096)?;
            let reserve = pint_field(p, "vram_reserve_mb", 768)?;
            let model_id = str_field(p, "model_id")?;
            let base_model_id = str_field(p, "base_model_id")?;
            let embedding_model = str_field(p, "embedding_model")?;
            let base_id = model_id
                .or(base_model_id)
                .unwrap_or_else(|| "deepseek-1.5b-indy_reads-reads".to_string());
            let base_mb = pint_field(p, "base_model_vram_mb", 1800)?;
            let emb_mb = pint_field(p, "embedding_model_vram_mb", 384)?;
            let emb_req = bool_field(p, "embedding_requested")?
                | bool_field(p, "dynamic_embedding")?
                | bool_field(p, "embedding_flash")?;
            let gpu_total = pint_field(p, "gpu_total_mb", 0)?;
            let gpu_free = match p.get("gpu_free_mb") {
                None => None,
                Some(v) => Some(pint(v, 0)?),
            };
            if gpu_total > 0 && gpu_free.is_some_and(|f| f > gpu_total) {
                return Err(err("gpu_free_mb exceeds gpu_total_mb"));
            }
            let eff = if gpu_total > 0 {
                budget.min(gpu_total)
            } else {
                budget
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
            slots.push(serde_json::json!({"action": base_action,
                "artifact_id": base_id, "artifact_kind": "base_model",
                "estimated_mb": base_mb}));
            let mut remaining = (alloc - used).max(0);
            for m in select(p, s, manifests)? {
                let id = m["adapter_id"]
                    .as_str()
                    .unwrap_or("unknown_adapter")
                    .to_string();
                let mb = pint_field(&m, "expected_vram_mb", 128)?;
                let ready = bool_field(&m, "hot_swap_ready")?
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
                slots.push(serde_json::json!({"action": action,
                    "artifact_id": id, "artifact_kind": "lora_adapter",
                    "estimated_mb": mb}));
            }
            if emb_req {
                slots.push(serde_json::json!({
                    // Flashing beside resident slots: fitting max_res
                    // alone overbooked VRAM already in use.
                    "action": if emb_mb > max_res {
                        "reject_slot"
                    } else if emb_mb > remaining {
                        "defer_embedding"
                    } else {
                        "flash_embedding_then_evict"
                    },
                    "artifact_id": embedding_model
                        .unwrap_or_else(|| "embedding-mini".to_string()),
                    "artifact_kind": "embedding_model", "estimated_mb": emb_mb}));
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
            Ok(serde_json::json!({
                "schema": "lucidota.model_vram_lora_preemption_plan.v1",
                "advisory_only": true, "decision": decision,
                "budget_vram_mb": budget, "effective_budget_mb": eff,
                "reserve_mb": reserve, "allocatable_now_mb": alloc,
                "estimated_resident_mb": used,
                "headroom_after_attached_mb": max_res - used,
                "slots": slots, "lora_context_token_ceiling": ceiling(p, s)?}))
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
        name: "model-vram".to_string(),
        codon: "vm".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference model VRAM LoRA preemption planner kernels (model_vram_scheduler.py port); payload object required; budget_vram_mb integer MB in [0, 1000000000000]; adapter_id non-blank unpadded <=4096 no invisible/control; dual_engine budget capped only by gpu_total_mb"
                .to_string(),
        contracts: vec![
            Contract {
                op: "plan".to_string(),
                description: "VRAM slot plan allow/defer/reject (GPU caller-supplied)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["payload"],"properties":{"payload":{"type":"object"},"state":{"type":"object"},"manifests":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["adapter_id"],"properties":{"adapter_id":{"type":"string","minLength":1,"maxLength":4096},"expected_vram_mb":{},"hot_swap_ready":{"type":"boolean"},"adapter_gguf_paths":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}},"source_sha256":{"type":"string","minLength":1,"maxLength":4096}}},"maxItems":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "dual_engine".to_string(),
                description: "Dual-engine residency envelope".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["payload"],"properties":{"payload":{"type":"object"},"state":{"type":"object"},"manifests":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["adapter_id"],"properties":{"adapter_id":{"type":"string","minLength":1,"maxLength":4096},"expected_vram_mb":{},"hot_swap_ready":{"type":"boolean"},"adapter_gguf_paths":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}},"source_sha256":{"type":"string","minLength":1,"maxLength":4096}}},"maxItems":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "select_adapters".to_string(),
                description: "Select adapters from caller-supplied manifests".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["payload", "manifests"],"properties":{"payload":{"type":"object"},"state":{"type":"object"},"manifests":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["adapter_id"],"properties":{"adapter_id":{"type":"string","minLength":1,"maxLength":4096},"expected_vram_mb":{},"hot_swap_ready":{"type":"boolean"},"adapter_gguf_paths":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}},"source_sha256":{"type":"string","minLength":1,"maxLength":4096}}},"maxItems":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "token_ceiling".to_string(),
                description: "LoRA context token ceiling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["payload"],"properties":{"payload":{"type":"object"},"state":{"type":"object"},"manifests":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["adapter_id"],"properties":{"adapter_id":{"type":"string","minLength":1,"maxLength":4096},"expected_vram_mb":{},"hot_swap_ready":{"type":"boolean"},"adapter_gguf_paths":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096}},"source_sha256":{"type":"string","minLength":1,"maxLength":4096}}},"maxItems":100000}}}),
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
