//! ref-quorum-vote (codon `qv`) — port of exchange/voting/vote.py (A59)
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

fn ballot_type(input: &Value) -> Result<&str, OrganelleError> {
    let v = field(input, "type")?;
    match v.as_str() {
        Some(t @ ("verdict" | "answer")) => Ok(t),
        _ => Err(err(format!(
            "type must be \"verdict\" or \"answer\", got {}",
            shape(v)
        ))),
    }
}
fn invisible(c: char) -> bool {
    is_invisible(c)
}
fn unpadded_nonblank(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s != s.trim() || s.chars().count() > 4096 || s.chars().any(invisible)
    {
        return Err(err(format!(
            "{what} must be non-blank and unpadded, <=4096 chars, no controls"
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
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 chars")));
    }
    Ok(String::from(s))
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn slug(model: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true; // strip leading
    for c in model.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "slug" => {
            check_fields(input, &["model"])?;
            Ok(serde_json::json!({"slug": slug(&text_of(input, "model")?)}))
        }
        "extract_verdict" => {
            check_fields(input, &["content"])?;
            let content = text_of(input, "content")?;
            let chars: Vec<char> = content.chars().collect();
            let tail: String = chars[chars.len().saturating_sub(300)..].iter().collect();
            let mut hits: Vec<&str> = Vec::new();
            for word in ["AUTHORIZED", "UNKNOWN", "DENIED"] {
                let mut start = 0;
                while let Some(i) = tail[start..].find(word) {
                    let i = start + i;
                    let before_ok = tail[..i].chars().last().is_none_or(|c| !is_word(c));
                    let after_ok = tail[i + word.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !is_word(c));
                    if before_ok && after_ok {
                        hits.push((i, word).1);
                    }
                    start = i + word.len();
                }
            }
            // hits collected per-word; re-sort by position via rescan:
            let mut best: Option<(usize, &str)> = None;
            for word in ["AUTHORIZED", "UNKNOWN", "DENIED"] {
                let mut start = 0;
                while let Some(i) = tail[start..].find(word) {
                    let i = start + i;
                    let before_ok = tail[..i].chars().last().is_none_or(|c| !is_word(c));
                    let after_ok = tail[i + word.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !is_word(c));
                    if before_ok && after_ok && best.is_none_or(|(bi, _)| i > bi) {
                        best = Some((i, word));
                    }
                    start = i + word.len();
                }
            }
            let _ = hits;
            Ok(serde_json::json!({"verdict": best.map(|(_, w)| w).unwrap_or("INVALID")}))
        }
        "normalize_answer" => {
            check_fields(input, &["content"])?;
            let t = text_of(input, "content")?.trim().to_lowercase();
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            let t = t
                .trim_end_matches(['.', '\u{201d}', '"', '\''])
                .trim()
                .to_string();
            let t: String = t.chars().take(200).collect();
            Ok(serde_json::json!({"normalized": t}))
        }
        "tally" => {
            check_fields(input, &["type", "votes"])?;
            let btype = ballot_type(input)?;
            let votes = field(input, "votes")?.as_array().ok_or_else(|| {
                err(format!(
                    "votes must be an array, got {}",
                    shape(&input["votes"])
                ))
            })?;
            if votes.len() > 100_000 {
                return Err(err("votes exceeds 100000 entries"));
            }
            // Borrowed total vote-text budget before cloning any field.
            let text_chars: usize = votes
                .iter()
                .flat_map(|v| ["vote", "normalized", "model"].iter().map(move |k| &v[*k]))
                .filter_map(|v| v.as_str())
                .map(|t| t.chars().count())
                .sum();
            if text_chars > 1_000_000 {
                return Err(err("vote text chars exceed 1000000"));
            }
            for (vi, v) in votes.iter().enumerate() {
                check_fields_named(
                    v,
                    &["vote", "valid", "normalized", "model"],
                    &format!("votes[{vi}]"),
                )?;
                let valid_v = v
                    .get("valid")
                    .ok_or_else(|| err(format!("votes[{vi}].valid: missing required field")))?;
                let is_valid = valid_v.as_bool().ok_or_else(|| {
                    err(format!(
                        "votes[{vi}].valid must be a boolean, got {}",
                        shape(valid_v)
                    ))
                })?;
                // Present fields are validated in both branches:
                // mistyped-but-ignored fields silently passed before.
                if let Some(vote) = v.get("vote") {
                    let vote = vote.as_str().ok_or_else(|| {
                        err(format!(
                            "votes[{vi}].vote must be a string, got {}",
                            shape(vote)
                        ))
                    })?;
                    if is_valid && btype == "verdict" {
                        unpadded_nonblank(vote, "vote.vote")?;
                        // Wave113: a valid verdict outside the enum
                        // could win a majority and be returned.
                        if !matches!(vote, "AUTHORIZED" | "UNKNOWN" | "DENIED") {
                            return Err(err("vote.vote must be AUTHORIZED, UNKNOWN, or DENIED"));
                        }
                    }
                }
                if let Some(norm) = v.get("normalized") {
                    let norm = norm.as_str().ok_or_else(|| {
                        err(format!(
                            "votes[{vi}].normalized must be a string, got {}",
                            shape(norm)
                        ))
                    })?;
                    // Wave113: padded normalized form clustered as a
                    // distinct identity from its canonical form. Empty
                    // stays a real cluster identity (pinned wave48).
                    if !norm.is_empty() {
                        unpadded_nonblank(norm, "vote.normalized")?;
                    }
                }
                if let Some(model) = v.get("model") {
                    let model = model.as_str().ok_or_else(|| {
                        err(format!(
                            "votes[{vi}].model must be a string, got {}",
                            shape(model)
                        ))
                    })?;
                    unpadded_nonblank(model, "vote.model")?;
                }
                if is_valid && btype == "verdict" && v["vote"].as_str().is_none() {
                    return Err(err("vote.vote required (string)"));
                }
                if is_valid && btype == "answer" {
                    if v["normalized"].as_str().is_none() {
                        return Err(err("vote.normalized required (string)"));
                    }
                    if v["model"].as_str().is_none() {
                        return Err(err("vote.model required (string)"));
                    }
                }
            }
            // Duplicate-model rejection applies to both ballot types
            // (verdict votes carrying a model were exempt before).
            {
                let mut seen = std::collections::HashSet::new();
                for v in votes.iter().filter(|v| v["valid"].as_bool() == Some(true)) {
                    if let Some(model) = v["model"].as_str() {
                        if !seen.insert(model) {
                            return Err(err("duplicate model in tally"));
                        }
                    }
                }
            }
            let valid: Vec<&Value> = votes
                .iter()
                .filter(|v| v["valid"].as_bool().unwrap_or(false))
                .collect();
            let n = votes.len();
            let quorum = n / 2 + 1;
            if valid.len() < quorum {
                return Ok(serde_json::json!({"verdict": "EXPIRED", "detail":
                    {"reason": format!("quorum {quorum} not reached ({} valid)", valid.len())}}));
            }
            if btype == "verdict" {
                // counts in first-seen order; max() keeps first maximum.
                let mut counts: Vec<(String, usize)> = Vec::new();
                let mut index: std::collections::HashMap<String, usize> =
                    std::collections::HashMap::new();
                for v in &valid {
                    let k = v["vote"].as_str().unwrap_or("").to_string();
                    match index.get(&k) {
                        Some(&i) => counts[i].1 += 1,
                        None => {
                            index.insert(k.clone(), counts.len());
                            counts.push((k, 1));
                        }
                    }
                }
                let (top, topn) = counts
                    .iter()
                    .fold(&counts[0], |a, b| if b.1 > a.1 { b } else { a })
                    .clone();
                let counts_json: serde_json::Map<String, Value> = counts
                    .iter()
                    .map(|(k, c)| (k.clone(), serde_json::json!(c)))
                    .collect();
                if (topn as f64) > valid.len() as f64 / 2.0 {
                    Ok(serde_json::json!({"verdict": top, "detail":
                        {"counts": counts_json, "majority": true}}))
                } else {
                    Ok(serde_json::json!({"verdict": "INCONCLUSIVE", "detail":
                        {"counts": counts_json, "majority": false,
                         "note": "no majority -> UNKNOWN per design"}}))
                }
            } else {
                let mut clusters: Vec<(String, Vec<String>)> = Vec::new();
                let mut index: std::collections::HashMap<String, usize> =
                    std::collections::HashMap::new();
                for v in &valid {
                    let k = v["normalized"].as_str().unwrap_or("").to_string();
                    match index.get(&k) {
                        Some(&i) => clusters[i].1.push(v["model"].as_str().unwrap_or("").into()),
                        None => {
                            index.insert(k.clone(), clusters.len());
                            clusters.push((k, vec![v["model"].as_str().unwrap_or("").into()]));
                        }
                    }
                }
                let (top_norm, members) = clusters
                    .iter()
                    .fold(
                        &clusters[0],
                        |a, b| if b.1.len() > a.1.len() { b } else { a },
                    )
                    .clone();
                let clusters_json: serde_json::Map<String, Value> = clusters
                    .iter()
                    .map(|(k, m)| (k.clone(), serde_json::json!(m.len())))
                    .collect();
                if (members.len() as f64) > valid.len() as f64 / 2.0 {
                    Ok(serde_json::json!({"verdict": top_norm, "detail":
                        {"clusters": clusters_json, "majority": true}}))
                } else {
                    Ok(serde_json::json!({"verdict": "INCONCLUSIVE", "detail":
                        {"clusters": clusters_json, "majority": false}}))
                }
            }
        }
        "ballot" => {
            check_fields(input, &["type", "text", "now_epoch"])?;
            let now = match input.get("now_epoch") {
                None => 0,
                Some(v) => v.as_i64().ok_or_else(|| {
                    err(format!("now_epoch must be an integer, got {}", shape(v)))
                })?,
            };
            let suffix = if ballot_type(input)? == "verdict" {
                "\nEvaluate the proposition above. Think step by step, then give your\nfinal verdict on its own line at the very end, exactly one word:\nAUTHORIZED or UNKNOWN or DENIED.\n\nFinal verdict:"
            } else {
                "\nAnswer with the final answer only, no explanation:"
            };
            let text = text_of(input, "text")?;
            if text.trim().is_empty() {
                return Err(err("text must be non-blank"));
            }
            let prompt = format!("{}\n{}", text.trim_end(), suffix);
            let hash = sha256_hex(prompt.as_bytes());
            let prompt_hash = &hash[..16];
            Ok(
                serde_json::json!({"prompt": prompt, "prompt_hash": prompt_hash,
                "ballot_id": format!("bal_{prompt_hash}_{:05}", now.rem_euclid(100000)),
                "default_voters": ["openai/gpt-oss-20b", "z-ai/glm-5.3-flash",
                    "nvidia/nemotron-3.5-lightning-30b-a3b"]}),
            )
        }
        "job_spec" => {
            check_fields(input, &["ballot_id", "voter", "prompt"])?;
            let voter = text_of(input, "voter")?;
            unpadded_nonblank(&voter, "voter")?;
            let ballot_id = text_of(input, "ballot_id")?;
            unpadded_nonblank(&ballot_id, "ballot_id")?;
            let prompt = text_of(input, "prompt")?;
            if prompt.trim().is_empty() {
                return Err(err("prompt must be non-blank"));
            }
            // Wave151: symbol-only voter slugified to "" and every
            // such voter shared one idempotency key.
            if slug(&voter).is_empty() {
                return Err(err("voter slug must be non-empty"));
            }
            Ok(serde_json::json!({
                "organelle": "voting", "capability": "inference",
                "input": {"messages": [{"role": "user",
                    "content": prompt}],
                    "model": voter, "temperature": 0, "max_tokens": 512},
                "idempotency_key": format!("ballot_{}_{}",
                    ballot_id, slug(&voter)),
                "data_class": "public", "max_cost": 0}))
        }
        "job_output" => {
            check_fields(input, &["status", "response"])?;
            // Required fields validated before the non-200 bypass:
            // absent status/response fell into "unknown" before.
            let status_v = field(input, "status")?;
            let status = status_v.as_i64().ok_or_else(|| {
                err(format!(
                    "status must be an integer, got {}",
                    shape(status_v)
                ))
            })?;
            let r = field(input, "response")?;
            if !r.is_object() {
                return Err(err(format!("response must be an object, got {}", shape(r))));
            }
            for key in ["executions", "receipts"] {
                if let Some(v) = r.get(key) {
                    let a = v
                        .as_array()
                        .ok_or_else(|| err(format!("response.{key} must be an array")))?;
                    // Wave113: echoed fields were untyped and these
                    // arrays unbounded.
                    if a.len() > 100_000 {
                        return Err(err(format!("response.{key} exceeds 100000 entries")));
                    }
                    for e in a {
                        if !e.is_object() {
                            return Err(err(format!("response.{key} entries must be objects")));
                        }
                    }
                }
            }
            if let Some(job) = r.get("job") {
                let job = job
                    .as_object()
                    .ok_or_else(|| err("response.job must be an object"))?;
                if let Some(state) = job.get("state") {
                    let state = state
                        .as_str()
                        .ok_or_else(|| err("response.job.state must be a string"))?;
                    unpadded_nonblank(state, "response.job.state")?;
                }
            }
            if let Some(exs) = r["executions"].as_array() {
                for ex in exs {
                    if let Some(m) = ex.get("actual_model") {
                        if !m.is_null() {
                            let m = m.as_str().ok_or_else(|| {
                                err("response.executions[].actual_model must be a string")
                            })?;
                            unpadded_nonblank(m, "actual_model")?;
                        }
                    }
                }
            }
            if let Some(rcs) = r["receipts"].as_array() {
                for rc in rcs {
                    for key in ["result", "id", "decision"] {
                        if let Some(v) = rc.get(key) {
                            let v = v.as_str().ok_or_else(|| {
                                err(format!("response.receipts[].{key} must be a string"))
                            })?;
                            if v.chars().count() > 1_000_000 {
                                return Err(err(format!(
                                    "response.receipts[].{key} exceeds 1000000 chars"
                                )));
                            }
                            if key != "decision" {
                                unpadded_nonblank(v, key)?;
                            }
                        }
                    }
                }
            }
            if status != 200 {
                return Ok(
                    serde_json::json!({"state": "unknown", "content": Value::Null,
                    "receipt_id": Value::Null, "model_actual": Value::Null}),
                );
            }
            let state = r["job"]["state"].clone();
            let mut model_actual = Value::Null;
            if let Some(exs) = r["executions"].as_array() {
                for ex in exs {
                    if !ex["actual_model"].is_null() {
                        model_actual = ex["actual_model"].clone();
                    }
                }
            }
            if let Some(rcs) = r["receipts"].as_array() {
                for rc in rcs {
                    if rc["result"].as_str() != Some("ok") {
                        continue;
                    }
                    let dec: Value = rc["decision"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_else(|| serde_json::json!({}));
                    if let Some(content) = dec["output"]["content"].as_str() {
                        if !content.is_empty() {
                            return Ok(serde_json::json!({"state": "done",
                                "content": content, "receipt_id": rc["id"],
                                "model_actual": model_actual}));
                        }
                    }
                }
            }
            Ok(serde_json::json!({"state": state, "content": Value::Null,
                "receipt_id": Value::Null, "model_actual": model_actual}))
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
        name: "quorum-vote".to_string(),
        codon: "qv".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Exchange quorum ballot tally (exchange/voting/vote.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "slug".to_string(),
                description: "Model slug; votes capped 100000; model non-blank unpadded <=4096 no invisible/control; voter slug non-empty; quorum is floor(n/2)+1".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["model"],"properties":{"model":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "extract_verdict".to_string(),
                description: "Last AUTHORIZED/UNKNOWN/DENIED in tail".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["content"],"properties":{"content":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "normalize_answer".to_string(),
                description: "Normalized answer clustering form".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["content"],"properties":{"content":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "tally".to_string(),
                description: "Quorum tally for verdict/answer ballots".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["type","votes"],"properties":{"type":{"type":"string","enum":["verdict","answer"]},"votes":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["valid"],"properties":{"vote":{"type":"string","maxLength":4096},"valid":{"type":"boolean"},"normalized":{"type":"string","maxLength":4096},"model":{"type":"string","maxLength":4096}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "ballot".to_string(),
                description: "Prompt, prompt hash, ballot id".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["type","text"],"properties":{"type":{"type":"string","enum":["verdict","answer"]},"text":{"type":"string","maxLength":1000000},"now_epoch":{"type":"integer","default":0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "job_spec".to_string(),
                description: "Exchange job spec for one voter".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["ballot_id","voter","prompt"],"properties":{"ballot_id":{"type":"string","maxLength":4096},"voter":{"type":"string","maxLength":4096},"prompt":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "job_output".to_string(),
                description: "Parse Exchange job response".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["response","status"],"properties":{"response":{"type":"object"},"status":{"type":"integer"}}}),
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
