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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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
fn brief(s: &str) -> String {
    echo(s)
}
fn clean_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
}
fn scaled_mean(known: &[f64]) -> f64 {
    // Sum in units of the max so finite scores cannot overflow the mean.
    let max = known.iter().copied().fold(0.0f64, f64::max);
    if max == 0.0 {
        return 0.0;
    }
    max * (known.iter().map(|x| x / max).sum::<f64>() / known.len() as f64)
}
fn clean_field(input: &Value, key: &str) -> Result<Option<String>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            let t = v
                .as_str()
                .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
            if !clean_str(t) {
                return Err(err(format!(
                    "{key} must be a non-blank unpadded string, no invisible/control"
                )));
            }
            Ok(Some(t.to_string()))
        }
    }
}
fn req_clean(input: &Value, key: &str) -> Result<String, OrganelleError> {
    field(input, key)?;
    clean_field(input, key)?.ok_or_else(|| err(format!("{key}: missing required field")))
}
fn clean_list(v: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{key} exceeds 100000")));
    }
    let mut total = 0usize;
    let mut out = Vec::with_capacity(a.len());
    for (i, x) in a.iter().enumerate() {
        let s = x
            .as_str()
            .ok_or_else(|| err(format!("{key}[{i}] must be a string, got {}", shape(x))))?;
        if !clean_str(s) {
            return Err(err(format!(
                "{key} must contain non-blank unpadded strings, no invisible/control"
            )));
        }
        total += s.len();
        if total > 1_000_000 {
            return Err(err(format!("{key} exceeds 1000000 total chars")));
        }
        out.push(s.to_string());
    }
    Ok(out)
}
fn opt_int(input: &Value, key: &str, lo: i64, hi: i64) -> Result<Option<i64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|n| (lo..=hi).contains(n))
            .map(Some)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be an integer in [{lo}, {hi}], got {}",
                    shape(v)
                ))
            }),
    }
}
fn msg_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"].as_str() == Some("text") || p["text"].is_string())
            .map(|p| p["text"].as_str().unwrap_or(""))
            .collect(),
        _ => String::new(),
    }
}
fn eff_score(stats: &Value) -> Result<Option<f64>, OrganelleError> {
    if stats.is_null() {
        return Ok(None);
    }
    let obj = stats
        .as_object()
        .ok_or_else(|| err("stats must be an object"))?;
    for k in obj.keys() {
        if !["latN", "ok", "fail", "tokTotal", "latTotalMs"].contains(&k.as_str()) {
            return Err(err(format!("unknown stats field {}", brief(k))));
        }
    }
    let get = |k: &str| -> Result<f64, OrganelleError> {
        match obj.get(k) {
            None => Ok(0.0),
            Some(v) => v
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 0.0)
                .ok_or_else(|| err(format!("stats.{k} must be a finite number >= 0"))),
        }
    };
    let (lat_n, ok, fail, tok, lat) = (
        get("latN")?,
        get("ok")?,
        get("fail")?,
        get("tokTotal")?,
        get("latTotalMs")?,
    );
    if lat_n.fract() != 0.0 || ok.fract() != 0.0 || fail.fract() != 0.0 {
        return Err(err("stats latN/ok/fail must be integer counts"));
    }
    if lat_n == 0.0 {
        return Ok(None);
    }
    let sr = ok / (ok + fail).max(1.0);
    let score = sr * (tok / (lat / 1000.0).max(1.0));
    if !score.is_finite() {
        return Err(err("efficiency score overflow"));
    }
    Ok(Some(if score == 0.0 { 0.0 } else { score }))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "select_nvidia" => &["messages", "max_tokens", "dense_override"],
        "timeout" => &["model", "model_timeouts", "lane_timeout_ms"],
        "efficiency" => &["lanes"],
        "order_models" => &["lane", "models", "cooldown", "quota_down", "stats", "pick"],
        "free_catalog" => &["payload"],
        "pace" => &["name", "now_ms", "state"],
        "classify_sig" => &["msg"],
        "pin" => &["model", "lanes"],
        "validate_kv_lane" => &["kv"],
        "tokens_of" => &["data"],
        "week_start" => &["ts_ms"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                brief(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "select_nvidia" => {
            let messages = input["messages"]
                .as_array()
                .ok_or_else(|| err("messages array required"))?;
            if messages.len() > 100_000 {
                return Err(err("messages exceeds 100000"));
            }
            let mut vision = false;
            let mut chars: usize = 0;
            for m in messages {
                let mo = m
                    .as_object()
                    .ok_or_else(|| err("message must be an object"))?;
                if let Some(r) = mo.get("role") {
                    if r.as_str().is_none_or(|s| !clean_str(s)) {
                        return Err(err("role must be a non-blank unpadded string"));
                    }
                }
                match mo.get("content") {
                    Some(Value::String(s)) => chars += s.encode_utf16().count(),
                    Some(Value::Array(parts)) => {
                        if parts.len() > 100_000 {
                            return Err(err("content parts exceeds 100000"));
                        }
                        for p in parts {
                            let po = p
                                .as_object()
                                .ok_or_else(|| err("content part must be an object"))?;
                            let ty = po
                                .get("type")
                                .and_then(|v| v.as_str())
                                .filter(|s| clean_str(s))
                                .ok_or_else(|| err("content part type required"))?;
                            if ty == "text" && !po.get("text").is_some_and(|v| v.is_string()) {
                                return Err(err("text part requires text string"));
                            }
                            if ty == "image_url" {
                                vision = true;
                                let url = po
                                    .get("image_url")
                                    .and_then(|v| v.get("url"))
                                    .and_then(|v| v.as_str())
                                    .filter(|s| clean_str(s));
                                if url.is_none() {
                                    return Err(err("image_url part requires url"));
                                }
                            }
                            if let Some(t) = po.get("text") {
                                if !t.is_string() {
                                    return Err(err("part text must be a string"));
                                }
                            }
                        }
                        chars += msg_text(&m["content"]).encode_utf16().count();
                    }
                    _ => return Err(err("message content must be a string or part array")),
                }
                if chars > 4_000_000 {
                    return Err(err("messages exceed 4000000 chars"));
                }
            }
            let prompt_tokens = (chars as f64 / 4.0).ceil() as u64;
            let max_out = opt_int(input, "max_tokens", 1, 1_000_000)?.unwrap_or(1024) as f64;
            let dense = clean_field(input, "dense_override")?
                .unwrap_or_else(|| "nvidia/nemotron-3-ultra-550b-a55b".to_string());
            let model = if vision {
                "nvidia/nemotron-3.5-super-vl-120b-a12b"
            } else if prompt_tokens >= 4000 || max_out >= 4096.0 {
                &dense
            } else if prompt_tokens < 1000 && max_out <= 512.0 {
                "nvidia/nemotron-3.5-bolt-e4b"
            } else {
                "poolside/laguna-xs-2.1"
            };
            Ok(serde_json::json!({"model": model,
                "prompt_tokens": prompt_tokens, "vision": vision, "pool": POOL}))
        }
        "timeout" => {
            let model = req_clean(input, "model")?;
            let lane_timeout = opt_int(input, "lane_timeout_ms", 1, 3_600_000)?;
            let mut override_ms: Option<u64> = None;
            if let Some(mt) = input.get("model_timeouts") {
                let obj = mt
                    .as_object()
                    .ok_or_else(|| err("model_timeouts must be an object"))?;
                if obj.len() > 100_000 {
                    return Err(err("model_timeouts exceeds 100000"));
                }
                for (k, v) in obj {
                    if !clean_str(k) {
                        return Err(err("model_timeouts keys must be clean"));
                    }
                    let ms = v
                        .as_i64()
                        .filter(|n| (1..=3_600_000).contains(n))
                        .ok_or_else(|| {
                            err("model_timeouts values must be integers in [1, 3600000]")
                        })?;
                    if *k == model {
                        override_ms = Some(ms as u64);
                    }
                }
            }
            let ms = override_ms
                .or_else(|| TIMEOUTS.iter().find(|(m, _)| *m == model).map(|(_, t)| *t))
                .or_else(|| lane_timeout.map(|n| n as u64))
                .unwrap_or(20000);
            Ok(serde_json::json!({"model": model, "timeout_ms": ms}))
        }
        "efficiency" => {
            let lanes_v = field(input, "lanes")?;
            let lanes = lanes_v
                .as_array()
                .ok_or_else(|| err(format!("lanes must be an array, got {}", shape(lanes_v))))?;
            if lanes.is_empty() {
                return Err(err("lanes must be non-empty"));
            }
            if lanes.len() > 100_000 {
                return Err(err("lanes exceeds 100000"));
            }
            let mut names = std::collections::HashSet::new();
            for (li, l) in lanes.iter().enumerate() {
                if !l.is_object() {
                    return Err(err(format!(
                        "lanes[{li}] must be an object, got {}",
                        shape(l)
                    )));
                }
                check_fields(l, &["name", "tier", "priority", "stats"])?;
                let name = req_clean(l, "name")?;
                if !names.insert(name) {
                    return Err(err("lane names must be unique"));
                }
                if let Some(t) = l.get("tier") {
                    if !matches!(t.as_str(), Some("keyed" | "keyless" | "other")) {
                        return Err(err("tier must be keyed, keyless, or other"));
                    }
                }
                if let Some(p) = l.get("priority") {
                    if p.as_f64().is_none_or(|x| !x.is_finite() || x < 0.0) {
                        return Err(err("priority must be a finite number >= 0"));
                    }
                }
                if let Some(s) = l.get("stats") {
                    eff_score(s)?;
                }
            }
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
                let scores: Vec<Option<f64>> = group
                    .iter()
                    .map(|l| eff_score(&l["stats"]))
                    .collect::<Result<_, _>>()?;
                let known: Vec<f64> = scores.iter().flatten().copied().collect();
                if known.is_empty() {
                    for (l, s) in group.iter().zip(&scores) {
                        ordered.push(serde_json::json!({"name": l["name"], "eff_score": s}));
                    }
                    continue;
                }
                let mean = scaled_mean(&known);
                let mut idx: Vec<usize> = (0..group.len()).collect();
                idx.sort_by(|&a, &b| {
                    let sa = scores[a].unwrap_or(mean);
                    let sb = scores[b].unwrap_or(mean);
                    sb.partial_cmp(&sa)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| {
                            group[a]["priority"]
                                .as_f64()
                                .unwrap_or(99.0)
                                .partial_cmp(&group[b]["priority"].as_f64().unwrap_or(99.0))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                });
                for i in idx {
                    ordered.push(serde_json::json!({"name": group[i]["name"],
                        "eff_score": scores[i]}));
                }
            }
            Ok(serde_json::json!({"ordered": ordered}))
        }
        "order_models" => {
            let lane = req_clean(input, "lane")?;
            let models = clean_list(field(input, "models")?, "models")?;
            let mut seen = std::collections::HashSet::new();
            if models.iter().any(|m| !seen.insert(m.clone())) {
                return Err(err("models must be unique"));
            }
            let cooldown = match input.get("cooldown") {
                None => Vec::new(),
                Some(v) => clean_list(v, "cooldown")?,
            };
            let quota = match input.get("quota_down") {
                None => Vec::new(),
                Some(v) => clean_list(v, "quota_down")?,
            };
            for (list, key) in [(&cooldown, "cooldown"), (&quota, "quota_down")] {
                let mut seen = std::collections::HashSet::new();
                if list.iter().any(|m| !seen.insert(m.as_str())) {
                    return Err(err(format!("{key} must be unique")));
                }
            }
            let cooldown_set: std::collections::HashSet<&str> =
                cooldown.iter().map(|m| m.as_str()).collect();
            let quota_set: std::collections::HashSet<&str> =
                quota.iter().map(|m| m.as_str()).collect();
            let pick = clean_field(input, "pick")?;
            if let Some(p) = &pick {
                if !models.contains(p) {
                    return Err(err("pick must be one of models"));
                }
            }
            let empty = Value::Object(Default::default());
            let stats = match input.get("stats") {
                None => &empty,
                Some(v) if v.is_object() => v,
                Some(_) => return Err(err("stats must be an object")),
            };
            for (k, v) in stats.as_object().unwrap() {
                if !clean_str(k) {
                    return Err(err("stats keys must be clean"));
                }
                eff_score(v)?;
            }
            let key = |m: &str| format!("{lane}::{m}");
            let alive: Vec<String> = models
                .into_iter()
                .filter(|m| {
                    !cooldown_set.contains(key(m).as_str()) && !quota_set.contains(key(m).as_str())
                })
                .collect();
            let score_of = |m: &str| -> Result<Option<f64>, OrganelleError> {
                match stats.get(key(m)) {
                    None => Ok(None),
                    Some(v) => eff_score(v),
                }
            };
            let scores: std::collections::HashMap<String, Option<f64>> = alive
                .iter()
                .map(|m| Ok((m.clone(), score_of(m)?)))
                .collect::<Result<_, OrganelleError>>()?;
            let known: Vec<f64> = scores.values().flatten().copied().collect();
            let mut ordered = alive;
            if !known.is_empty() {
                let mean = scaled_mean(&known);
                ordered.sort_by(|a, b| {
                    scores[b]
                        .unwrap_or(mean)
                        .partial_cmp(&scores[a].unwrap_or(mean))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            if let Some(pick) = pick {
                if !cooldown_set.contains(key(&pick).as_str())
                    && !quota_set.contains(key(&pick).as_str())
                {
                    ordered.retain(|m| m != &pick);
                    ordered.insert(0, pick);
                }
            }
            Ok(serde_json::json!({"ordered": ordered}))
        }
        "free_catalog" => {
            let payload_v = field(input, "payload")?;
            let payload = payload_v.as_object().map(|_| payload_v).ok_or_else(|| {
                err(format!(
                    "payload must be an object, got {}",
                    shape(payload_v)
                ))
            })?;
            let data_v = field(payload, "data")?;
            let data = data_v
                .as_array()
                .ok_or_else(|| err(format!("data must be an array, got {}", shape(data_v))))?;
            if data.len() > 100_000 {
                return Err(err("payload.data exceeds 100000"));
            }
            let mut ids: Vec<String> = Vec::new();
            for m in data {
                if !m.is_object() {
                    return Err(err("catalog entry must be an object"));
                }
                let id = match m.get("id") {
                    None => continue,
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| err("catalog id must be a string"))?,
                };
                if !id.ends_with(":free") || id.len() <= ":free".len() || id == "openrouter/free" {
                    continue;
                }
                if !clean_str(id) {
                    return Err(err("catalog id must be unpadded"));
                }
                let pricing = m
                    .get("pricing")
                    .filter(|v| v.is_object())
                    .ok_or_else(|| err("free catalog entry requires pricing object"))?;
                let price = |k: &str| -> Result<f64, OrganelleError> {
                    match pricing.get(k) {
                        Some(Value::String(s)) => {
                            if s.starts_with('-') {
                                return Err(err("price must be >= 0"));
                            }
                            s.parse::<f64>()
                                .ok()
                                .filter(|x| x.is_finite() && *x >= 0.0)
                                .map(|x| {
                                    // A nonzero price that underflows
                                    // f64 ("1e-999") is not free.
                                    if x == 0.0 && s.chars().any(|c| ('1'..='9').contains(&c)) {
                                        f64::MIN_POSITIVE
                                    } else {
                                        x
                                    }
                                })
                                .ok_or_else(|| err("price must be a finite number >= 0"))
                        }
                        Some(Value::Number(n)) => n
                            .as_f64()
                            .filter(|x| x.is_finite() && *x >= 0.0)
                            .ok_or_else(|| err("price must be a finite number >= 0")),
                        _ => Err(err("pricing prompt/completion required")),
                    }
                };
                if price("prompt")? != 0.0 || price("completion")? != 0.0 {
                    continue;
                }
                if let Some(arch) = m.get("architecture") {
                    let arch = arch
                        .as_object()
                        .ok_or_else(|| err("architecture must be an object"))?;
                    let mut has_text = [true, true];
                    for (i, k) in ["input_modalities", "output_modalities"].iter().enumerate() {
                        if let Some(v) = arch.get(*k) {
                            let mods = clean_list(v, k)?;
                            has_text[i] = mods.iter().any(|x| x == "text");
                        }
                    }
                    if !has_text[0] || !has_text[1] {
                        continue;
                    }
                }
                if ids.iter().any(|x| x == id) {
                    return Err(err("duplicate free catalog id"));
                }
                ids.push(id.to_string());
            }
            ids.sort();
            ids.truncate(10);
            Ok(serde_json::json!({"models": if ids.is_empty() {
                Value::Null } else { serde_json::json!(ids) }}))
        }
        "pace" => {
            let name = req_clean(input, "name")?;
            field(input, "now_ms")?;
            let now = opt_int(input, "now_ms", 0, i64::MAX / 2)?
                .ok_or_else(|| err("now_ms: missing required field"))? as f64;
            let ceil = match name.as_str() {
                "kilo" => 200.0,
                "ovh" => 120.0,
                other => {
                    if ["kilo", "ovh"].contains(&other.to_lowercase().as_str()) {
                        return Err(err("pace name case mismatch"));
                    }
                    if let Some(s) = input.get("state") {
                        check_fields(s, &["tokens", "updated"])?;
                        if let Some(v) = s.get("tokens") {
                            v.as_f64()
                                .filter(|x| x.is_finite() && *x >= 0.0)
                                .ok_or_else(|| err("state.tokens out of range"))?;
                        }
                        if let Some(v) = s.get("updated") {
                            v.as_f64()
                                .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0)
                                .ok_or_else(|| err("state.updated must be an integer"))?;
                        }
                    }
                    return Ok(serde_json::json!({"take": true, "left": Value::Null,
                        "tokens": Value::Null}));
                }
            };
            let (mut tokens, updated) = match input.get("state") {
                None => (ceil, now),
                Some(s) => {
                    check_fields(s, &["tokens", "updated"])?;
                    let tokens = match s.get("tokens") {
                        None => ceil,
                        Some(v) => v
                            .as_f64()
                            .filter(|x| x.is_finite() && *x >= 0.0 && *x <= ceil)
                            .ok_or_else(|| err("state.tokens out of range"))?,
                    };
                    let updated = match s.get("updated") {
                        None => now,
                        Some(v) => v
                            .as_f64()
                            .filter(|n| n.is_finite() && *n >= 0.0 && *n <= now && n.fract() == 0.0)
                            .ok_or_else(|| err("state.updated must be an integer <= now_ms"))?,
                    };
                    (tokens, updated)
                }
            };
            tokens = ceil.min(tokens + ((now - updated) / 1000.0) * (ceil / 3600.0));
            let left = tokens.floor() as i64;
            let take = tokens >= 1.0;
            if take {
                tokens -= 1.0;
            }
            if tokens == 0.0 {
                tokens = 0.0;
            }
            Ok(serde_json::json!({"take": take, "left": left,
                "state": {"tokens": tokens, "updated": now}}))
        }
        "classify_sig" => {
            let raw = text_of(input, "msg")?;
            if raw.chars().count() > 1_000_000 {
                return Err(err("msg exceeds 1000000 chars"));
            }
            let m = raw.to_lowercase();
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
            let model = req_clean(input, "model")?;
            if model.chars().any(|c| c.is_whitespace()) {
                return Err(err("model must not contain whitespace"));
            }
            let lanes = clean_list(field(input, "lanes")?, "lanes")?;
            let mut seen = std::collections::HashSet::new();
            if lanes.iter().any(|l| !seen.insert(l.clone())) {
                return Err(err("lanes must be unique"));
            }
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
            let data_v = field(input, "data")?;
            let data = data_v
                .as_object()
                .map(|_| data_v)
                .ok_or_else(|| err(format!("data must be an object, got {}", shape(data_v))))?;
            let u_v = field(data, "usage")?;
            let u = u_v
                .as_object()
                .map(|_| u_v)
                .ok_or_else(|| err(format!("usage must be an object, got {}", shape(u_v))))?;
            let get = |k: &str| -> Result<Option<f64>, OrganelleError> {
                match u.get(k) {
                    None | Some(Value::Null) => Ok(None),
                    // Wave153: fractional counts silently floored.
                    Some(v) => v
                        .as_f64()
                        .filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e12 && x.fract() == 0.0)
                        .map(Some)
                        .ok_or_else(|| {
                            err(format!("{k} must be an integer >= 0, got {}", shape(v)))
                        }),
                }
            };
            let total = get("total_tokens")?;
            let prompt = get("prompt_tokens")?;
            let completion = get("completion_tokens")?;
            let t = match total {
                Some(x) => x,
                None => prompt.unwrap_or(0.0) + completion.unwrap_or(0.0),
            };
            if t > 1e12 {
                return Err(err("usage tokens overflow"));
            }
            Ok(serde_json::json!({"tokens": t.floor() as i64}))
        }
        "week_start" => {
            field(input, "ts_ms")?;
            let ts = opt_int(input, "ts_ms", -62_167_219_200_000, 253_402_300_799_999)?
                .ok_or_else(|| err("ts_ms: missing required field"))? as i128;
            let day = 86_400_000i128;
            let days = ts.div_euclid(day);
            let dow = (days + 4).rem_euclid(7);
            let start = (days - (dow + 6) % 7) * day;
            Ok(serde_json::json!({"week_start_ms": start as i64}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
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
    if s.len() > 4096
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(p) = port {
        if p.is_empty()
            || (p.len() > 1 && p.starts_with('0'))
            || !p.bytes().all(|b| b.is_ascii_digit())
            || p.parse::<u32>().map_or(true, |n| n == 0 || n > 65535)
        {
            return false;
        }
    }
    !host.is_empty()
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !host.contains("..")
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ai-router".to_string(), codon: "ar".to_string(),
        version: "1.0.0".to_string(), description: "Reference ai-router size selection/timeouts/efficiency ordering (free-stack ai-router.js port); models unique non-blank unpadded <=4096 no invisible/control; max_tokens integer in [1, 1000000]; usage tokens integer >= 0; lane_timeout_ms integer in [1, 3600000]".to_string(),
        contracts: vec![Contract { op: "select_nvidia".to_string(), description: "Size-based NVIDIA model selection".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"messages":{"type":"array","items":{"type":"object"},"maxItems":100000},"max_tokens":{"type":"integer","minimum":1,"maximum":1000000,"default":1024},"dense_override":{"type":"string","maxLength":4096}},"required":["messages"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "timeout".to_string(), description: "Per-model attempt timeout".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"model":{"type":"string","maxLength":4096},"model_timeouts":{"type":"object","additionalProperties":{"type":"integer","minimum":1,"maximum":3600000}},"lane_timeout_ms":{"type":"integer","minimum":1,"maximum":3600000}},"required":["model"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "efficiency".to_string(), description: "effScore + efficiency ordering of lanes/models".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"lanes":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","maxLength":4096},"tier":{"type":"string","enum":["keyed","keyless","other"]},"priority":{"type":"number","minimum":0},"stats":{"type":"object","additionalProperties":false,"properties":{"latN":{"type":"number","minimum":0},"ok":{"type":"number","minimum":0},"fail":{"type":"number","minimum":0},"tokTotal":{"type":"number","minimum":0},"latTotalMs":{"type":"number","minimum":0}}}},"required":["name"]},"maxItems":100000}},"required":["lanes"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "order_models".to_string(), description: "Cooldown/quota/efficiency model ordering".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"lane":{"type":"string","maxLength":4096},"models":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"cooldown":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"quota_down":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"stats":{"type":"object","additionalProperties":{"type":"object"}},"pick":{"type":"string","maxLength":4096}},"required":["lane","models"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "free_catalog".to_string(), description: "OpenRouter free-model catalog filter".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"payload":{"type":"object","required":["data"],"properties":{"data":{"type":"array","items":{"type":"object"},"maxItems":100000}}}},"required":["payload"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "pace".to_string(), description: "Token-bucket pacing take/left".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","maxLength":4096},"now_ms":{"type":"integer","minimum":0},"state":{"type":"object","additionalProperties":false,"properties":{"tokens":{"type":"number","minimum":0},"updated":{"type":"integer","minimum":0}}}},"required":["name","now_ms"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "classify_sig".to_string(), description: "Failure signature classification".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"msg":{"type":"string","maxLength":1000000}},"required":["msg"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "pin".to_string(), description: "Explicit model pin parsing".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"model":{"type":"string","maxLength":4096},"lanes":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000}},"required":["model","lanes"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "validate_kv_lane".to_string(), description: "KV lane record validation".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"kv":{"type":"object"}},"required":["kv"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "tokens_of".to_string(), description: "Usage token extraction".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"data":{"type":"object"}},"required":["data"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "week_start".to_string(), description: "Monday 00:00 UTC week start".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"ts_ms":{"type":"integer","minimum":-62167219200000i64,"maximum":253402300799999i64}},"required":["ts_ms"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
