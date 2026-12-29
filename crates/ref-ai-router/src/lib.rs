//! ref-ai-router (codon `ar`) — port of free-stack/workers/ai-router.js (A49-A51)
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const POOL: [&str; 8] = [
    "nvidia/nemotron-3-ultra-550b-a55b",
    "nvidia/nemotron-3.5-bolt-e4b",
    "poolside/laguna-xs-2.1",
    "nvidia/nemotron-3.5-lightning-30b-a3b",
    "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning",
    "nvidia/nemotron-3.5-super-vl-120b-a12b",
    "google/gemma-4-31b-it",
    "meta/muse-glimmer-30b",
];
const TIMEOUTS: [(&str, u64); 8] = [
    ("nvidia/nemotron-3-ultra-550b-a55b", 120000),
    ("google/gemma-4-31b-it", 60000),
    ("nvidia/nemotron-3.5-super-vl-120b-a12b", 60000),
    ("nvidia/nemotron-3.5-bolt-e4b", 30000),
    ("poolside/laguna-xs-2.1", 30000),
    ("nvidia/nemotron-3.5-lightning-30b-a3b", 30000),
    ("nvidia/nemotron-3-nano-omni-30b-a3b-reasoning", 30000),
    ("meta/muse-glimmer-30b", 30000),
];
fn msg_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"].as_str() == Some("text") || p["text"].is_string())
            .map(|p| p["text"].as_str().unwrap_or(""))
            .collect(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
fn eff_score(stats: &Value) -> Option<f64> {
    // effScore: null when unexplored (no state or latN == 0).
    if stats.is_null() || stats["latN"].as_f64().unwrap_or(0.0) == 0.0 {
        return None;
    }
    let ok = stats["ok"].as_f64().unwrap_or(0.0);
    let fail = stats["fail"].as_f64().unwrap_or(0.0);
    let sr = ok / (ok + fail).max(1.0);
    Some(
        sr * (stats["tokTotal"].as_f64().unwrap_or(0.0)
            / (stats["latTotalMs"].as_f64().unwrap_or(0.0) / 1000.0).max(1.0)),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "select_nvidia" => {
            let messages = input["messages"].as_array().cloned().unwrap_or_default();
            let vision = messages.iter().any(|m| {
                m["content"].as_array().is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|p| p["type"].as_str() == Some("image_url"))
                })
            });
            let chars: usize = messages
                .iter()
                .map(|m| msg_text(&m["content"]).encode_utf16().count())
                .sum();
            let prompt_tokens = (chars as f64 / 4.0).ceil() as u64;
            let max_out = input["max_tokens"].as_f64().unwrap_or(1024.0);
            let dense = input["dense_override"]
                .as_str()
                .unwrap_or("nvidia/nemotron-3-ultra-550b-a55b");
            let model = if vision {
                "nvidia/nemotron-3.5-super-vl-120b-a12b"
            } else if prompt_tokens >= 4000 || max_out >= 4096.0 {
                dense
            } else if prompt_tokens < 1000 && max_out <= 512.0 {
                "nvidia/nemotron-3.5-bolt-e4b"
            } else {
                "poolside/laguna-xs-2.1"
            };
            Ok(serde_json::json!({"model": model,
                "prompt_tokens": prompt_tokens, "vision": vision, "pool": POOL}))
        }
        "timeout" => {
            let model = text_of(input, "model")?;
            let ms = input["model_timeouts"][&model]
                .as_u64()
                .or_else(|| TIMEOUTS.iter().find(|(m, _)| *m == model).map(|(_, t)| *t))
                .or_else(|| input["lane_timeout_ms"].as_u64())
                .unwrap_or(20000);
            Ok(serde_json::json!({"model": model, "timeout_ms": ms}))
        }
        "efficiency" => {
            // orderEfficiency: tier groups (keyed<keyless<other), within
            // tier effScore desc, unexplored = mean, priority tiebreak.
            let lanes = input["lanes"]
                .as_array()
                .ok_or_else(|| err("lanes array required"))?;
            let tier_rank = |t: &str| match t {
                "keyed" => 0,
                "keyless" => 1,
                _ => 9,
            };
            let mut tiers: Vec<String> = Vec::new();
            for l in lanes {
                let t = l["tier"].as_str().unwrap_or("keyed").to_string();
                if !tiers.contains(&t) {
                    tiers.push(t);
                }
            }
            tiers.sort_by_key(|t| tier_rank(t));
            let mut ordered: Vec<Value> = Vec::new();
            for t in &tiers {
                let group: Vec<&Value> = lanes
                    .iter()
                    .filter(|l| l["tier"].as_str().unwrap_or("keyed") == t)
                    .collect();
                let known: Vec<f64> = group
                    .iter()
                    .filter_map(|l| eff_score(&l["stats"]))
                    .collect();
                if known.is_empty() {
                    ordered.extend(group.iter().map(|l| {
                        serde_json::json!({
                        "name": l["name"], "eff_score": eff_score(&l["stats"])})
                    }));
                    continue;
                }
                let mean = known.iter().sum::<f64>() / known.len() as f64;
                let mut idx: Vec<usize> = (0..group.len()).collect();
                idx.sort_by(|&a, &b| {
                    let sa = eff_score(&group[a]["stats"]).unwrap_or(mean);
                    let sb = eff_score(&group[b]["stats"]).unwrap_or(mean);
                    sb.partial_cmp(&sa).unwrap().then_with(|| {
                        group[a]["priority"]
                            .as_f64()
                            .unwrap_or(99.0)
                            .partial_cmp(&group[b]["priority"].as_f64().unwrap_or(99.0))
                            .unwrap()
                    })
                });
                for i in idx {
                    ordered.push(serde_json::json!({"name": group[i]["name"],
                        "eff_score": eff_score(&group[i]["stats"])}));
                }
            }
            Ok(serde_json::json!({"ordered": ordered}))
        }
        "order_models" => {
            let lane = input["lane"].as_str().unwrap_or("");
            let models = str_list(&input["models"])?;
            let cooldown = str_list(&input["cooldown"]).unwrap_or_default();
            let quota = str_list(&input["quota_down"]).unwrap_or_default();
            let key = |m: &str| format!("{lane}::{m}");
            let alive: Vec<String> = models
                .into_iter()
                .filter(|m| !cooldown.contains(&key(m)) && !quota.contains(&key(m)))
                .collect();
            let stats = &input["stats"];
            let known: Vec<f64> = alive
                .iter()
                .filter_map(|m| eff_score(&stats[key(m)]))
                .collect();
            let mut ordered = alive.clone();
            if !known.is_empty() {
                let mean = known.iter().sum::<f64>() / known.len() as f64;
                ordered.sort_by(|a, b| {
                    let sa = eff_score(&stats[key(a)]).unwrap_or(mean);
                    let sb = eff_score(&stats[key(b)]).unwrap_or(mean);
                    sb.partial_cmp(&sa).unwrap()
                });
            }
            if let Some(pick) = input["pick"].as_str() {
                if !cooldown.contains(&key(pick)) && !quota.contains(&key(pick)) {
                    ordered.retain(|m| m != pick);
                    ordered.insert(0, pick.to_string());
                }
            }
            Ok(serde_json::json!({"ordered": ordered}))
        }
        "free_catalog" => {
            let data = match input["payload"]["data"].as_array() {
                Some(d) => d.clone(),
                None => return Ok(serde_json::json!({"models": Value::Null})),
            };
            let mut ids: Vec<String> = Vec::new();
            for m in &data {
                let id = m["id"].as_str().unwrap_or("");
                if !id.ends_with(":free") || id == "openrouter/free" {
                    continue;
                }
                let price = |k: &str| -> f64 {
                    match &m["pricing"][k] {
                        Value::String(s) => s.parse().unwrap_or(f64::NAN),
                        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                        _ => f64::NAN,
                    }
                };
                if price("prompt") != 0.0 || price("completion") != 0.0 {
                    continue;
                }
                let arch = &m["architecture"];
                let has_text = |k: &str| {
                    arch[k]
                        .as_array()
                        .is_none_or(|a| a.iter().any(|x| x.as_str() == Some("text")))
                };
                if !has_text("input_modalities") || !has_text("output_modalities") {
                    continue;
                }
                ids.push(id.to_string());
            }
            ids.sort();
            ids.truncate(10);
            Ok(serde_json::json!({"models": if ids.is_empty() {
                Value::Null } else { serde_json::json!(ids) }}))
        }
        "pace" => {
            let name = text_of(input, "name")?;
            let ceil = match name.as_str() {
                "kilo" => 200.0,
                "ovh" => 120.0,
                _ => {
                    return Ok(serde_json::json!({"take": true, "left": Value::Null,
                    "tokens": Value::Null}))
                }
            };
            let now = input["now_ms"].as_f64().unwrap_or(0.0);
            let (mut tokens, updated) = match input.get("state") {
                Some(s) if s.is_object() => (
                    s["tokens"].as_f64().unwrap_or(ceil),
                    s["updated"].as_f64().unwrap_or(now),
                ),
                _ => (ceil, now),
            };
            tokens = ceil.min(tokens + ((now - updated) / 1000.0) * (ceil / 3600.0));
            let left = tokens.floor() as i64;
            let take = tokens >= 1.0;
            if take {
                tokens -= 1.0;
            }
            Ok(serde_json::json!({"take": take, "left": left,
                "state": {"tokens": tokens, "updated": now}}))
        }
        "classify_sig" => {
            let m = text_of(input, "msg")?.to_lowercase();
            let sig = if m.contains("timeout")
                || m.contains("timed out")
                || m.contains("timedout")
                || m.contains("abort")
            {
                "timeout"
            } else if m.contains("network")
                || m.contains("fetch failed")
                || m.contains("econnrefused")
                || m.contains("enotfound")
                || m.contains("edns")
                || m.contains("socket")
            {
                "network"
            } else if m.contains("too many requests")
                || m.contains("rate limit")
                || m.contains("rate-limit")
                || m.contains("ratelimit")
                || has_word(&m, "429")
            {
                "rate-limit"
            } else if let Some(code) = find_5xx(&m) {
                return Ok(serde_json::json!({"sig": format!("http-{code}")}));
            } else if has_word(&m, "401")
                || has_word(&m, "403")
                || m.contains("unauthorized")
                || m.contains("forbidden")
            {
                "auth"
            } else if has_word(&m, "404") || m.contains("not found") {
                "not-found"
            } else {
                "unknown"
            };
            Ok(serde_json::json!({"sig": sig}))
        }
        "pin" => {
            let model = text_of(input, "model")?;
            let lanes = str_list(&input["lanes"])?;
            let parsed = model.split_once('/').and_then(|(prefix, rest)| {
                if prefix.is_empty() || rest.is_empty() {
                    return None;
                }
                let lane = if prefix == "nim" { "nvidia" } else { prefix };
                if lanes.iter().any(|l| l == lane) {
                    Some(serde_json::json!({"lane": lane, "model": rest}))
                } else {
                    None
                }
            });
            Ok(serde_json::json!({"pin": parsed}))
        }
        "validate_kv_lane" => {
            let kv = &input["kv"];
            let problem = if !kv.is_object() {
                Some("body must be a lane object")
            } else if !valid_lane_name(kv["name"].as_str().unwrap_or("")) {
                Some("name must match [a-z0-9_-]{2,41}")
            } else if !valid_https(kv["baseUrl"].as_str().unwrap_or("")) {
                Some("baseUrl must be an https URL")
            } else if kv.get("weight").is_some_and(|w| {
                let x = w.as_f64().unwrap_or(0.0);
                !(x > 0.0 && x <= 100.0)
            }) {
                Some("weight must be 1..100")
            } else {
                None
            };
            Ok(serde_json::json!({"ok": problem.is_none(), "problem": problem}))
        }
        "tokens_of" => {
            let u = &input["data"]["usage"];
            let t = if !u["total_tokens"].is_null() {
                u["total_tokens"].as_f64()
            } else {
                Some(
                    u["prompt_tokens"].as_f64().unwrap_or(0.0)
                        + u["completion_tokens"].as_f64().unwrap_or(0.0),
                )
            };
            let tokens = match t {
                Some(x) if x.is_finite() && x > 0.0 => x.floor() as i64,
                _ => 0,
            };
            Ok(serde_json::json!({"tokens": tokens}))
        }
        "week_start" => {
            let ts = input["ts_ms"].as_i64().unwrap_or(0);
            let day = 86_400_000i64;
            let days = ts.div_euclid(day);
            // 1970-01-01 was Thursday; JS getUTCDay Sun=0..Sat=6.
            let dow = (days + 4).rem_euclid(7);
            let start = (days - (dow + 6) % 7) * day;
            Ok(serde_json::json!({"week_start_ms": start}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}
fn has_word(m: &str, word: &str) -> bool {
    let bytes = m.as_bytes();
    let mut start = 0;
    while let Some(i) = m[start..].find(word) {
        let i = start + i;
        let before = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        let after = i + word.len() >= m.len()
            || !(bytes[i + word.len()].is_ascii_alphanumeric() || bytes[i + word.len()] == b'_');
        if before && after {
            return true;
        }
        start = i + word.len();
    }
    false
}
fn find_5xx(m: &str) -> Option<String> {
    let chars: Vec<char> = m.chars().collect();
    for i in 0..chars.len().saturating_sub(2) {
        if chars[i] == '5' && chars[i + 1].is_ascii_digit() && chars[i + 2].is_ascii_digit() {
            let before = i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
            let after =
                i + 3 >= chars.len() || !(chars[i + 3].is_alphanumeric() || chars[i + 3] == '_');
            if before && after {
                return Some(chars[i..i + 3].iter().collect());
            }
        }
    }
    None
}
fn valid_lane_name(s: &str) -> bool {
    let b = s.as_bytes();
    (2..=41).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}
fn valid_https(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest.starts_with('/')
            && !rest.chars().next().is_none_or(|c| c.is_whitespace())
            && rest
                .split('/')
                .next()
                .is_some_and(|h| !h.is_empty() && !h.chars().any(|c| c.is_whitespace()))
    })
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ai-router".to_string(), codon: "ar".to_string(),
        version: "1.0.0".to_string(), description: "Reference ai-router size selection/timeouts/efficiency ordering (free-stack ai-router.js port)".to_string(),
        contracts: vec![Contract { op: "select_nvidia".to_string(), description: "Size-based NVIDIA model selection".to_string(), input_schema: serde_json::json!({"type":"object","required":["messages"]}), mutation_class: None, required_capability: None },
Contract { op: "timeout".to_string(), description: "Per-model attempt timeout".to_string(), input_schema: serde_json::json!({"type":"object","required":["model"]}), mutation_class: None, required_capability: None },
Contract { op: "efficiency".to_string(), description: "effScore + efficiency ordering of lanes/models".to_string(), input_schema: serde_json::json!({"type":"object","required":["lanes"]}), mutation_class: None, required_capability: None },
Contract { op: "free_catalog".to_string(), description: "OpenRouter free-model catalog filter".to_string(), input_schema: serde_json::json!({"type":"object","required":["payload"]}), mutation_class: None, required_capability: None },
Contract { op: "pace".to_string(), description: "Token-bucket pacing take/left".to_string(), input_schema: serde_json::json!({"type":"object","required":["name", "now_ms"]}), mutation_class: None, required_capability: None },
Contract { op: "classify_sig".to_string(), description: "Failure signature classification".to_string(), input_schema: serde_json::json!({"type":"object","required":["msg"]}), mutation_class: None, required_capability: None },
Contract { op: "pin".to_string(), description: "Explicit model pin parsing".to_string(), input_schema: serde_json::json!({"type":"object","required":["model", "lanes"]}), mutation_class: None, required_capability: None },
Contract { op: "validate_kv_lane".to_string(), description: "KV lane record validation".to_string(), input_schema: serde_json::json!({"type":"object","required":["kv"]}), mutation_class: None, required_capability: None },
Contract { op: "tokens_of".to_string(), description: "Usage token extraction".to_string(), input_schema: serde_json::json!({"type":"object","required":["data"]}), mutation_class: None, required_capability: None },
Contract { op: "week_start".to_string(), description: "Monday 00:00 UTC week start".to_string(), input_schema: serde_json::json!({"type":"object","required":["ts_ms"]}), mutation_class: None, required_capability: None }],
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
