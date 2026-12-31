//! ref-p6-dedup (codon `p6`) — port of organelle/factory/jobs/p6v21/assembly/src/u1.rs+u4.rs+u6.rs (A43/A45/A46) (batch10 lane AB). ReadOnly, Proven.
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

/// Wave103: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
/// Wave103: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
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
        .ok_or_else(|| err("object input required"))?;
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
fn canon_config(c: &str) -> Result<String, OrganelleError> {
    let t = c.trim();
    if t.is_empty() {
        return Err(err(format!(
            "config is empty after trimming, cannot canonicalize: {}",
            echo(c)
        )));
    }
    Ok(match serde_json::from_str::<Value>(t) {
        // Sort keys explicitly: serde_json preserve_order feature unification
        // (enabled elsewhere in the workspace) otherwise makes the
        // "canonical" config depend on input key order.
        Ok(v) => canon_value(&v),
        Err(_) => t.to_string(),
    })
}
fn canon_value(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canon_value(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canon_value).collect();
            format!("[{}]", inner.join(","))
        }
        other => serde_json::to_string(other).unwrap(),
    }
}
fn nonblank(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = text_of(input, key)?;
    if v.trim().is_empty() {
        return Err(err(format!("{key} required (non-blank string)")));
    }
    Ok(v.trim().to_string())
}
fn nonblank_capped(input: &Value, key: &str) -> Result<String, OrganelleError> {
    // Identity strings (model/hash/chunk/rep) are bounded; padded values
    // still normalize by trimming (pinned semantics).
    let v = nonblank(input, key)?;
    // Wave103: canonical identity; bidi/invisible lookalike
    // hash/chunk/model/rep were distinct beside the plain name.
    if v.len() > 4096 || !canonical(&v) {
        return Err(err(format!("{key} exceeds 4096 cap")));
    }
    Ok(v)
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "canonical_key" => {
            check_fields(input, &["model", "config"])?;
            if text_of(input, "config")?.len() > 1_000_000 {
                return Err(err("config exceeds 1000000 cap"));
            }
            Ok(
                serde_json::json!({"model":nonblank_capped(input,"model")?.trim().to_lowercase(),
   "config":canon_config(&text_of(input,"config")?)?}),
            )
        }
        "group_by_hash" => {
            check_fields(input, &["refs"])?;
            cap_len(
                input["refs"].as_array().map(|a| a.len()).unwrap_or(0),
                "refs",
            )?;
            let mut map: std::collections::BTreeMap<String, Vec<String>> = Default::default();
            let mut seen_chunks = std::collections::HashSet::new();
            // Wave103: total ref-text budget on borrowed strings
            // before cloning into the map/output.
            let mut total_text = 0usize;
            for r in input["refs"].as_array().ok_or_else(|| err("refs array"))? {
                check_fields(r, &["content_sha256", "chunk_id"])?;
                total_text += r["content_sha256"].as_str().map(|s| s.len()).unwrap_or(0)
                    + r["chunk_id"].as_str().map(|s| s.len()).unwrap_or(0);
                if total_text > 10_000_000 {
                    return Err(err("refs total text exceeds 10000000 budget"));
                }
                let hash = nonblank_capped(r, "content_sha256")?;
                let chunk = nonblank_capped(r, "chunk_id")?;
                if !seen_chunks.insert(chunk.clone()) {
                    return Err(err("duplicate chunk_id"));
                }
                map.entry(hash).or_default().push(chunk);
            }
            let tasks:Vec<Value>=map.into_iter().map(|(h,mut m)|{m.sort();
   serde_json::json!({"content_sha256":h,"rep_chunk_id":m.first().cloned().unwrap_or_default(),"members":m})}).collect();
            Ok(serde_json::json!({"tasks":tasks}))
        }
        "fan_out" => {
            check_fields(
                input,
                &[
                    "members",
                    "rep_chunk_id",
                    "content_sha256",
                    "model",
                    "config",
                ],
            )?;
            // Scalar fields first: mistyped model/config/hash/rep must
            // not be masked by members shape/cap/duplicate errors.
            let rep = nonblank_capped(input, "rep_chunk_id")?;
            let hash = nonblank_capped(input, "content_sha256")?;
            let model = nonblank_capped(input, "model")?;
            let config = nonblank(input, "config")?;
            if config.len() > 1_000_000 {
                return Err(err("config exceeds 1000000 cap"));
            }
            // Members cap before element conversion/cloning.
            cap_len(
                input["members"].as_array().map(|a| a.len()).unwrap_or(0),
                "members",
            )?;
            let members: Vec<String> = str_list(&input["members"])?
                .iter()
                .map(|m| m.trim().to_string())
                .collect();
            if members.iter().any(|m| m.len() > 4096 || !canonical(m)) {
                return Err(err("members exceeds 4096 cap"));
            }
            // Rows clone config/model/hash/rep per member: budget the
            // amplification instead of materializing unbounded output.
            let per_row = config.len() + model.len() + hash.len() + rep.len();
            if members.len().saturating_mul(per_row) > 10_000_000 {
                return Err(err("fan_out row payload exceeds 10000000 budget"));
            }
            let mut seen = std::collections::HashSet::new();
            for m in &members {
                if m.trim().is_empty() {
                    return Err(err("members must be non-blank strings"));
                }
                if !seen.insert(m.clone()) {
                    return Err(err("duplicate member"));
                }
            }
            if !members.contains(&rep) {
                return Err(err("rep_chunk_id must be a member"));
            }
            let rows: Vec<Value> = members
                .iter()
                .map(|m| {
                    serde_json::json!({
   "chunk_id":m,"content_sha256":hash,"model":model,
   "config":config,"rep_chunk_id":rep,
   "state":"embedded","queue_from":"blocked"})
                })
                .collect();
            Ok(serde_json::json!({"rows":rows,"count":rows.len()}))
        }
        "is_filtered" => {
            check_fields(input, &["text", "scope"])?;
            let text = text_of(input, "text")?;
            if text.len() > 1_000_000 {
                return Err(err("text exceeds 1000000 cap"));
            }
            let scope = text_of(input, "scope")?;
            if scope != "whitespace" && scope != "separators" {
                return Err(err("scope must be whitespace or separators"));
            }
            let filtered = text.trim().is_empty()
                || (scope == "separators" && {
                    let t = text.trim();
                    !t.is_empty()
                        && t.chars()
                            .all(|c| matches!(c, '-' | '#' | '>' | ' ' | '\t' | '\n' | '\r'))
                });
            Ok(serde_json::json!({"filtered":filtered,"scope":scope}))
        }
        "constants" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({"lease_secs":600,"heartbeat_secs":60,
   "max_registry_attempts":3,"max_error_chars":500,"drain_batch_size":8,
   "busy_timeout_ms":30000,"max_sweep_passes":10}))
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
        name: "p6-dedup".to_string(), codon: "p6".to_string(),
        version: "1.0.0".to_string(), description: "Reference P6 content-hash grouping fan-out near-empty filter (u1/u4/u6 A43 A45 A46 port)".to_string(),
        contracts: vec![Contract { op: "canonical_key".to_string(), description: "Canonical model+config key".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"model":{"type":"string","minLength":1,"maxLength":4096},"config":{"type":"string","minLength":1,"maxLength":1000000}},"required":["model","config"]}), mutation_class: None, required_capability: None },
Contract { op: "group_by_hash".to_string(), description: "Group chunk refs by content hash, rep=first sorted".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"refs":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"properties":{"content_sha256":{"type":"string","minLength":1,"maxLength":4096},"chunk_id":{"type":"string","minLength":1,"maxLength":4096}},"required":["content_sha256","chunk_id"]}}},"required":["refs"]}), mutation_class: None, required_capability: None },
Contract { op: "fan_out".to_string(), description: "Representative fan-out completion plan (DB caller-applied)".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"members":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"rep_chunk_id":{"type":"string","minLength":1,"maxLength":4096},"content_sha256":{"type":"string","minLength":1,"maxLength":4096},"model":{"type":"string","minLength":1,"maxLength":4096},"config":{"type":"string","minLength":1,"maxLength":1000000}},"required":["members","rep_chunk_id","content_sha256","model","config"]}), mutation_class: None, required_capability: None },
Contract { op: "is_filtered".to_string(), description: "Near-empty filter whitespace/separators".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000},"scope":{"type":"string","enum":["whitespace","separators"]}},"required":["text","scope"]}), mutation_class: None, required_capability: None },
Contract { op: "constants".to_string(), description: "Lease/heartbeat/batch constants".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
