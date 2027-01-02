//! ref-compute-router (codon `cx`) — port of compute/router.py (A54)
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
/// Wave154: extended invisible set (variation selectors incl.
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
/// Wave154: name the actual JSON shape; missing vs null vs mistyped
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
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
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
fn clean(s: &str) -> Result<(), OrganelleError> {
    if s.is_empty() || s.trim() != s || s.len() > 4096 || s.chars().any(is_invisible) {
        return Err(err(
            "identities must be non-blank, unpadded, <= 4096 chars, no invisible/control",
        ));
    }
    Ok(())
}
fn canonical_class(s: &str) -> Result<(), OrganelleError> {
    clean(s)?;
    if !s
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(err("class names must be canonical lowercase"));
    }
    Ok(())
}
const EXTRA_FIELDS: &[&str] = &[
    "value",
    "priority",
    "priority_minted_by",
    "second_opinion",
    "characterizes",
    "characterizes_source",
    "campaign",
];
fn clean_reason(s: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s.len() > 4096 || s.chars().any(is_invisible) {
        return Err(err(
            "reasons/notes must be non-blank, <= 4096 chars, no invisible/control",
        ));
    }
    Ok(())
}
fn validate_extra(extra: &Value) -> Result<(), OrganelleError> {
    check_fields(extra, EXTRA_FIELDS)?;
    for key in ["priority_minted_by", "characterizes_source", "campaign"] {
        if let Some(v) = opt_str(extra, key)? {
            clean(v)?;
        }
    }
    Ok(())
}
fn validate_task(task: &Value) -> Result<(), OrganelleError> {
    check_fields(
        task,
        &[
            "task_class",
            "security_class",
            "failure_cost",
            "input_size",
            "extra",
        ],
    )?;
    if let Some(tc) = opt_str(task, "task_class")? {
        canonical_class(tc)?;
    }
    if let Some(sc) = opt_str(task, "security_class")? {
        if !["low", "medium", "high", "critical"].contains(&sc) {
            return Err(err("security_class must be low/medium/high/critical"));
        }
    }
    if let Some(fc) = opt_str(task, "failure_cost")? {
        if !["low", "medium", "high", "extreme"].contains(&fc) {
            return Err(err("failure_cost must be low/medium/high/extreme"));
        }
    }
    Ok(())
}
fn req_obj<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    let v = field(input, key)?;
    if v.is_object() {
        Ok(v)
    } else {
        Err(err(format!("{key} must be an object, got {}", shape(v))))
    }
}
fn opt_obj<'a>(input: &'a Value, key: &str) -> Result<Option<&'a Value>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) if v.is_object() => Ok(Some(v)),
        Some(v) => Err(err(format!("{key} must be an object, got {}", shape(v)))),
    }
}
fn opt_str<'a>(input: &'a Value, key: &str) -> Result<Option<&'a str>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v)))),
    }
}
fn opt_nonblank_str<'a>(input: &'a Value, key: &str) -> Result<Option<&'a str>, OrganelleError> {
    match opt_str(input, key)? {
        Some(s) if s.trim().is_empty() => Err(err(format!("{key} must be non-blank"))),
        other => Ok(other),
    }
}
fn opt_bool(input: &Value, key: &str, default: bool) -> Result<bool, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}
fn valid_keys(v: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err(format!("{key} exceeds 100000 entries")));
    }
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    let mut keys = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let k = item
            .as_str()
            .ok_or_else(|| err(format!("{key}[{i}] must be a string, got {}", shape(item))))?;
        total += k.len();
        if total > 1_000_000 {
            return Err(err(format!("{key} exceeds 1000000 total chars")));
        }
        if clean(k).is_err() || !seen.insert(k) {
            return Err(err(format!(
                "{key} entries must be unique non-blank strings, no invisible/control"
            )));
        }
        keys.push(k.to_string());
    }
    Ok(keys)
}
fn extra_of(task: &Value) -> Result<Value, OrganelleError> {
    match opt_obj(task, "extra")? {
        Some(e) => {
            validate_extra(e)?;
            Ok(e.clone())
        }
        None => Ok(serde_json::json!({})),
    }
}
fn task_value(extra: &Value) -> Result<f64, OrganelleError> {
    if !extra.is_object() {
        return Err(err("extra required (object)"));
    }
    validate_extra(extra)?;
    match extra.get("value") {
        None => Ok(0.0),
        Some(v) => {
            let n = match v.as_f64() {
                Some(n) => n,
                None => v
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .ok_or_else(|| err("extra.value must be a finite number"))?,
            };
            if !n.is_finite() {
                return Err(err("extra.value must be a finite number"));
            }
            Ok(nz(n.clamp(0.0, 1.0)))
        }
    }
}
fn production_priority(extra: &Value) -> Result<String, OrganelleError> {
    if !extra.is_object() {
        return Err(err("extra required (object)"));
    }
    validate_extra(extra)?;
    // Validate value even when explicit priority shadows it.
    task_value(extra)?;
    let minted_by = opt_str(extra, "priority_minted_by")?;
    if let Some(explicit) = opt_str(extra, "priority")? {
        if !["P0", "P1", "P2", "P3", "P4", "P5"].contains(&explicit) {
            return Err(err("extra.priority must be one of P0..P5"));
        }
        if (explicit == "P0" || explicit == "P1") && minted_by != Some("governor") {
            return Ok("P2".into());
        }
        return Ok(explicit.into());
    }
    let value = task_value(extra)?;
    for (bar, pri) in [(0.8, "P1"), (0.5, "P2"), (0.3, "P3"), (0.0, "P4")] {
        if value >= bar {
            return Ok(pri.into());
        }
    }
    Ok("P4".into())
}
fn priority_order(p: &str) -> i64 {
    match p {
        "P0" => 0,
        "P1" => 1,
        "P2" => 2,
        "P3" => 3,
        "P4" => 4,
        _ => 5,
    }
}
fn choose_strategy(task: &Value, nvidia: bool, cheap: bool) -> Result<String, OrganelleError> {
    if !task.is_object() {
        return Err(err("task required (object)"));
    }
    validate_task(task)?;
    let extra = extra_of(task)?;
    // Validate value/second_opinion even on early-return paths.
    task_value(&extra)?;
    opt_bool(&extra, "second_opinion", false)?;
    let high = ["high", "critical"].contains(&opt_str(task, "security_class")?.unwrap_or(""))
        || ["high", "extreme"].contains(&opt_str(task, "failure_cost")?.unwrap_or(""));
    let input_size = match task.get("input_size") {
        None => 0,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| err("task.input_size must be a non-negative integer"))?,
    };
    if opt_bool(&extra, "second_opinion", false)? && nvidia {
        return Ok("cross_check".into());
    }
    if high && input_size > 50000 {
        return Ok("war_room".into());
    }
    if nvidia && cheap && task_value(&extra)? >= 0.3 {
        return Ok("cascade".into());
    }
    Ok("single".into())
}
fn compat_prefixes(task_class: &str) -> Option<&'static [&'static str]> {
    match task_class {
        "inference" | "reasoning" | "retrieval" | "debugging" | "instruction" => {
            Some(&["nvidia/", "ai-router/", "local/lucidota-agent", "gemini/"])
        }
        "code_execution" => Some(&["local/"]),
        _ => None,
    }
}
fn prefix_match(key: &str, allowed: &str) -> bool {
    // Boundary-aware: "nvidia/" needs a non-empty suffix and
    // "local/lucidota-agent" must not match "...-agent-evil".
    if let Some(prefix) = allowed.strip_suffix('/') {
        key.len() > allowed.len() && key.starts_with(allowed) && !prefix.is_empty()
    } else {
        key == allowed
            || key
                .strip_prefix(allowed)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "task_value" => {
            check_fields(input, &["extra"])?;
            Ok(serde_json::json!({"value": task_value(req_obj(input, "extra")?)?}))
        }
        "priority" => {
            check_fields(input, &["extra"])?;
            Ok(serde_json::json!({
                "priority": production_priority(req_obj(input, "extra")?)?}))
        }
        "strategy" => {
            check_fields(input, &["task", "nvidia_feasible", "cheap_feasible"])?;
            Ok(serde_json::json!({"strategy": choose_strategy(
                req_obj(input, "task")?,
                opt_bool(input, "nvidia_feasible", false)?,
                opt_bool(input, "cheap_feasible", false)?)?}))
        }
        "compat" => {
            check_fields(input, &["task_class", "feasible"])?;
            field(input, "task_class")?;
            let task_class = opt_nonblank_str(input, "task_class")?
                .ok_or_else(|| err("task_class: missing required field"))?;
            canonical_class(task_class)?;
            let feasible = valid_keys(field(input, "feasible")?, "feasible")?;
            let mut infeasible = serde_json::Map::new();
            let kept: Vec<String> = match compat_prefixes(task_class) {
                None => feasible.clone(),
                Some(allowed) => feasible
                    .iter()
                    .filter(|k| {
                        let ok = allowed.iter().any(|p| prefix_match(k, p));
                        if !ok {
                            infeasible.insert(
                                (*k).clone(),
                                Value::String(format!("task-class incompatible: {task_class}")),
                            );
                        }
                        ok
                    })
                    .cloned()
                    .collect(),
            };
            Ok(serde_json::json!({"feasible": kept, "infeasible": infeasible}))
        }
        "rank" => {
            check_fields(
                input,
                &[
                    "task",
                    "feasible",
                    "infeasible",
                    "exclude",
                    "budget_infeasible",
                    "campaign_valid",
                    "quota",
                ],
            )?;
            // _route_impl with registry/budget/quality caller-supplied:
            // feasible entries {key, has_evidence, quality, quality_note};
            // budget_infeasible {key: reason} pre-applied by caller.
            let task = req_obj(input, "task")?.clone();
            validate_task(&task)?;
            // Validate campaign_valid/quota up front: empty-feasible early
            // return previously shadowed their mistypes.
            opt_bool(input, "campaign_valid", false)?;
            if let Some(q) = opt_obj(input, "quota")? {
                check_fields(q, &["utilization"])?;
                if let Some(v) = q.get("utilization") {
                    v.as_f64()
                        .filter(|u| u.is_finite() && *u >= 0.0)
                        .ok_or_else(|| err("quota.utilization must be a finite number >= 0"))?;
                }
            }
            let extra = extra_of(&task)?;
            // Validate shadowed extra fields before any empty-feasible
            // early return can mask their mistypes.
            task_value(&extra)?;
            production_priority(&extra)?;
            if let Some(v) = extra.get("characterizes") {
                valid_keys(v, "characterizes")?;
            }
            let task_class = opt_nonblank_str(&task, "task_class")?.unwrap_or("");
            let mut infeasible: serde_json::Map<String, Value> = match opt_obj(input, "infeasible")?
            {
                None => Default::default(),
                Some(o) => {
                    if o.as_object().unwrap().len() > 100_000 {
                        return Err(err("infeasible exceeds 100000 entries"));
                    }
                    let mut total = 0usize;
                    for (k, v) in o.as_object().unwrap() {
                        clean(k)?;
                        match v.as_str() {
                            Some(r) => {
                                clean_reason(r)?;
                                total += k.len() + r.len();
                                if total > 1_000_000 {
                                    return Err(err("infeasible exceeds 1000000 total chars"));
                                }
                            }
                            _ => return Err(err("infeasible reasons must be non-blank strings")),
                        }
                    }
                    o.as_object().unwrap().clone()
                }
            };
            let feasible_v = field(input, "feasible")?;
            let feasible_arr = feasible_v.as_array().ok_or_else(|| {
                err(format!(
                    "feasible must be an array, got {}",
                    shape(feasible_v)
                ))
            })?;
            if feasible_arr.len() > 100_000 {
                return Err(err("feasible exceeds 100000 entries"));
            }
            let mut feasible: Vec<Value> = feasible_arr.clone();
            {
                let mut seen = std::collections::HashSet::new();
                let mut total = 0usize;
                for f in &feasible {
                    check_fields(f, &["key", "has_evidence", "quality", "quality_note"])?;
                    field(f, "key")
                        .map_err(|_| err("feasible entry key: missing required field"))?;
                    let k = opt_nonblank_str(f, "key")?
                        .ok_or_else(|| err("feasible entry key: missing required field"))?;
                    clean(k)?;
                    total += k.len();
                    if total > 1_000_000 {
                        return Err(err("feasible exceeds 1000000 total key chars"));
                    }
                    if !seen.insert(k.to_string()) {
                        return Err(err("feasible keys must be unique"));
                    }
                    opt_bool(f, "has_evidence", false)?;
                    if let Some(q) = f.get("quality") {
                        let q = q
                            .as_f64()
                            .filter(|q| q.is_finite() && (0.0..=1.0).contains(q))
                            .ok_or_else(|| err("quality must be a number in [0,1]"))?;
                        let _ = q;
                    }
                    if let Some(note) = opt_str(f, "quality_note")? {
                        clean_reason(note)?;
                    }
                }
            }
            // compat
            if let Some(allowed) = compat_prefixes(task_class) {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    let ok = allowed.iter().any(|p| prefix_match(k, p));
                    if !ok {
                        infeasible.insert(
                            k.into(),
                            Value::String(format!("task-class incompatible: {task_class}")),
                        );
                    }
                    ok
                });
            }
            if let Some(exclude) = input.get("exclude") {
                let excluded = valid_keys(exclude, "exclude")?;
                let excluded_set: std::collections::HashSet<&str> =
                    excluded.iter().map(|k| k.as_str()).collect();
                feasible.retain(|f| !f["key"].as_str().is_some_and(|k| excluded_set.contains(k)));
                for k in excluded {
                    infeasible.insert(
                        k,
                        Value::String("FALLBACK_EXCLUDED: failed on an earlier attempt".into()),
                    );
                }
            }
            // characterizes_source (RT-B3)
            let cells: Vec<String> = match extra.get("characterizes") {
                None => Vec::new(),
                Some(v) => valid_keys(v, "characterizes")?,
            };
            let mut csrc = opt_nonblank_str(&extra, "characterizes_source")?.map(String::from);
            let mut csrc_note = String::new();
            if csrc.is_some() && cells.is_empty() {
                csrc_note = format!(
                    "characterizes_source={} IGNORED: no characterizes cell list (RT-B3)",
                    csrc.as_deref().unwrap()
                );
                csrc = None;
            }
            if let Some(c) = &csrc {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    // Wave154: raw prefix matched local/agent-evil for
                    // source local/agent; boundary-match like compat.
                    let ok = prefix_match(k, c.as_str());
                    if !ok {
                        infeasible
                            .insert(k.into(), Value::String(format!("cannot characterize {c}")));
                    }
                    ok
                });
            }
            if let Some(budget) = opt_obj(input, "budget_infeasible")? {
                let budget = budget.as_object().unwrap().clone();
                if budget.len() > 100_000 {
                    return Err(err("budget_infeasible exceeds 100000 entries"));
                }
                let mut total = 0usize;
                for (k, v) in &budget {
                    clean(k)?;
                    match v.as_str() {
                        Some(r) => {
                            clean_reason(r)?;
                            total += k.len() + r.len();
                            if total > 1_000_000 {
                                return Err(err("budget_infeasible exceeds 1000000 total chars"));
                            }
                        }
                        _ => {
                            return Err(err("budget_infeasible reasons must be non-blank strings"))
                        }
                    }
                }
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    match budget.get(k) {
                        Some(reason) => {
                            infeasible.insert(
                                k.into(),
                                Value::String(format!("budget: {}", reason.as_str().unwrap_or(""))),
                            );
                            false
                        }
                        None => true,
                    }
                });
            }
            let no_feasible = |infeasible: &serde_json::Map<String, Value>| {
                let mut items: Vec<(&String, &Value)> = infeasible.iter().collect();
                items.sort_by(|a, b| a.0.cmp(b.0));
                serde_json::json!({"chosen_source": Value::Null,
                    "feasible_sources": [], "infeasible": infeasible,
                    "strategy": "single",
                    "reason": format!("NO_FEASIBLE_SOURCE: {}", items.iter()
                        .map(|(k, v)| format!("{k} ({})", v.as_str().unwrap_or("")))
                        .collect::<Vec<_>>().join("; "))})
            };
            if feasible.is_empty() {
                return Ok(no_feasible(&infeasible));
            }
            // scarce trivia gate
            let value = task_value(&extra)?;
            let campaign = opt_str(&extra, "campaign")?;
            let campaign_ok = opt_bool(input, "campaign_valid", false)?;
            let mut campaign_note = String::new();
            if let Some(campaign) = campaign {
                if !campaign_ok {
                    campaign_note = format!("campaign={campaign} IGNORED: unrecognized (RT-B4)");
                }
            }
            // campaign_valid alone (no campaign named) must not open
            // the scarce-resource reserve.
            let campaign_gate = campaign.is_some() && campaign_ok;
            if value < 0.3 && csrc.is_none() && !campaign_gate {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    if k.starts_with("nvidia/") {
                        infeasible.insert(
                            k.into(),
                            Value::String(format!(
                                "STRATEGIC_RESOURCE_RESERVED: task value {value} below bar 0.3"
                            )),
                        );
                        false
                    } else {
                        true
                    }
                });
            }
            if feasible.is_empty() {
                return Ok(no_feasible(&infeasible));
            }
            let nvidia_ok = feasible
                .iter()
                .any(|f| f["key"].as_str().unwrap_or("").starts_with("nvidia/"));
            let cheap_ok = feasible
                .iter()
                .any(|f| !f["key"].as_str().unwrap_or("").starts_with("nvidia/"));
            let mut strategy = choose_strategy(&task, nvidia_ok, cheap_ok)?;
            if (strategy == "war_room" || strategy == "cross_check")
                && !feasible.iter().any(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    k.starts_with("nvidia/") || k.starts_with("ai-router/")
                })
            {
                strategy = "single".into();
            }
            let priority = production_priority(&extra)?;
            let pri = priority_order(&priority);
            let utilization = match opt_obj(input, "quota")? {
                None => 1.0,
                Some(q) => match q.get("utilization") {
                    None => 1.0,
                    Some(v) => v
                        .as_f64()
                        .filter(|u| u.is_finite() && *u >= 0.0)
                        .ok_or_else(|| err("quota.utilization must be a finite number >= 0"))?,
                },
            };
            let latency_class: [(&str, i64); 5] = [
                ("local/local-subprocess", 0),
                ("local/litebox-linux-userland", 1),
                ("ai-router/ai-router-free", 1),
                ("nvidia/nvidia-nim-hosted", 2),
                ("local/lucidota-agent", 3),
            ];
            let rank_key = |f: &Value| {
                let k = f["key"].as_str().unwrap_or("");
                let has_ev = f["has_evidence"].as_bool().unwrap_or(false);
                let qual = f["quality"].as_f64().unwrap_or(0.0);
                let scarce = k.starts_with("nvidia/");
                let waste = if scarce && value >= 0.3 && utilization < 0.5 {
                    0
                } else {
                    1
                };
                let strat_ok = if (strategy == "war_room" || strategy == "cross_check")
                    && !(k.starts_with("nvidia/") || k.starts_with("ai-router/"))
                {
                    1
                } else {
                    0
                };
                let latency = latency_class
                    .iter()
                    .find(|(p, _)| prefix_match(k, p))
                    .map(|(_, c)| *c)
                    .unwrap_or(9);
                (
                    pri,
                    if has_ev { 0 } else { 1 },
                    -qual,
                    waste,
                    strat_ok,
                    latency,
                    if scarce { 1 } else { 0 },
                    k.to_string(),
                )
            };
            type RankKey = (i64, i64, f64, i64, i64, i64, i64, String);
            let mut ranked: Vec<RankKey> = feasible.iter().map(rank_key).collect();
            ranked.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let best = &ranked[0];
            let best_key = best.7.clone();
            let best_entry = feasible
                .iter()
                .find(|f| f["key"].as_str() == Some(best_key.as_str()))
                .unwrap();
            let has_ev = best.1 == 0;
            let qnote = best_entry["quality_note"]
                .as_str()
                .unwrap_or("no quality data");
            let notes = [csrc_note, campaign_note]
                .into_iter()
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let reason = format!(
                "chose {best_key}: priority={}, effective_quality={} ({qnote}), waste_avoidance={}, strategy={strategy}, policy=gov-1.1{}",
                priority,
                if has_ev { format!("{:.3}", nz(-best.2)) } else { "UNKNOWN".into() },
                if best.3 == 0 { "yes" } else { "no" },
                if notes.is_empty() { String::new() } else { format!(" [{notes}]") });
            let mut feasible_sources: Vec<String> = feasible
                .iter()
                .map(|f| f["key"].as_str().unwrap_or("").into())
                .collect();
            feasible_sources.sort();
            let mut infeasible_sorted = serde_json::Map::new();
            let mut ikeys: Vec<&String> = infeasible.keys().collect();
            ikeys.sort();
            for k in ikeys {
                infeasible_sorted.insert(k.clone(), infeasible[k].clone());
            }
            Ok(serde_json::json!({"chosen_source": best_key,
                "feasible_sources": feasible_sources,
                "infeasible": infeasible_sorted, "strategy": strategy,
                "predicted_success": if has_ev { serde_json::json!(nz(-best.2)) }
                    else { Value::Null },
                "reason": reason,
                "ranked": ranked.iter().map(|r| r.7.clone()).collect::<Vec<_>>()}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            brief(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "compute-router".to_string(),
        codon: "cx".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference deterministic lexicographic compute router (compute/router.py port); identities no invisible/control; characterizes_source boundary-matched; missing/null/mistyped fields distinct"
                .to_string(),
        contracts: vec![
            Contract {
                op: "task_value".to_string(),
                description: "Sanitized proposer value".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"extra":{"type":"object","additionalProperties":false,"properties":{"value":{},"priority":{"type":"string","enum":["P0","P1","P2","P3","P4","P5"]},"priority_minted_by":{"type":"string","maxLength":4096},"second_opinion":{"type":"boolean","default":false},"characterizes":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"characterizes_source":{"type":"string","maxLength":4096},"campaign":{"type":"string","maxLength":4096}}}},"required":["extra"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "priority".to_string(),
                description: "Production priority with minting guard".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"extra":{"type":"object","additionalProperties":false,"properties":{"value":{},"priority":{"type":"string","enum":["P0","P1","P2","P3","P4","P5"]},"priority_minted_by":{"type":"string","maxLength":4096},"second_opinion":{"type":"boolean","default":false},"characterizes":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"characterizes_source":{"type":"string","maxLength":4096},"campaign":{"type":"string","maxLength":4096}}}},"required":["extra"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "strategy".to_string(),
                description: "choose_strategy cascade/war_room/cross_check/single".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"task":{"type":"object","additionalProperties":false,"properties":{"task_class":{"type":"string","maxLength":4096},"security_class":{"type":"string","enum":["low","medium","high","critical"]},"failure_cost":{"type":"string","enum":["low","medium","high","extreme"]},"input_size":{"type":"integer","minimum":0},"extra":{"type":"object","additionalProperties":false,"properties":{"value":{},"priority":{"type":"string","enum":["P0","P1","P2","P3","P4","P5"]},"priority_minted_by":{"type":"string","maxLength":4096},"second_opinion":{"type":"boolean","default":false},"characterizes":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"characterizes_source":{"type":"string","maxLength":4096},"campaign":{"type":"string","maxLength":4096}}}}},"nvidia_feasible":{"type":"boolean","default":false},"cheap_feasible":{"type":"boolean","default":false}},"required":["task"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "compat".to_string(),
                description: "Task-class compatibility filter".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"task_class":{"type":"string","maxLength":4096},"feasible":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000}},"required":["task_class","feasible"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "rank".to_string(),
                description: "Lexicographic ranking over supplied feasible sources".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"task":{"type":"object","additionalProperties":false,"properties":{"task_class":{"type":"string","maxLength":4096},"security_class":{"type":"string","enum":["low","medium","high","critical"]},"failure_cost":{"type":"string","enum":["low","medium","high","extreme"]},"input_size":{"type":"integer","minimum":0},"extra":{"type":"object","additionalProperties":false,"properties":{"value":{},"priority":{"type":"string","enum":["P0","P1","P2","P3","P4","P5"]},"priority_minted_by":{"type":"string","maxLength":4096},"second_opinion":{"type":"boolean","default":false},"characterizes":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"characterizes_source":{"type":"string","maxLength":4096},"campaign":{"type":"string","maxLength":4096}}}}},"feasible":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{"key":{"type":"string","maxLength":4096},"has_evidence":{"type":"boolean","default":false},"quality":{"type":"number","minimum":0,"maximum":1},"quality_note":{"type":"string","maxLength":4096}},"required":["key"]},"maxItems":100000},"infeasible":{"type":"object","additionalProperties":{"type":"string","maxLength":4096}},"exclude":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000},"budget_infeasible":{"type":"object","additionalProperties":{"type":"string","maxLength":4096}},"campaign_valid":{"type":"boolean","default":false},"quota":{"type":"object","additionalProperties":false,"properties":{"utilization":{"type":"number","minimum":0}}}},"required":["task","feasible"]}),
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
