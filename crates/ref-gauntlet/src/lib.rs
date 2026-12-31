//! ref-gauntlet (codon `gu`) — port of remote-migrations/diogenes/scripts/groq_gauntlet.py (A69/A82)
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

const ADVERSARIAL_PROMPT: &str = "You are a brutally honest computational mathematician and senior engineer.\nYou have zero patience for slop, fake math, or copy-paste jobs dressed up as research.\n\nRead this hybrid algorithm code. Tear it apart. Then score it.\n\nCODE:\n{code}\n\nEVALUATION CRITERIA (be savage on each):\n1. MATHEMATICAL NOVELTY (1-10): Is there a genuine mathematical fusion, or did the LLM just paste two files together? Does a new equation or operator emerge?\n2. IMPLEMENTATION CORRECTNESS (1-10): Does the code actually implement what the docstring claims? Are the formulas right?\n3. FUSION DEPTH (1-10): Are the parent algorithms truly integrated at the mathematical level, or just coexisting in the same file?\n4. UTILITY (1-10): Could this actually be useful for something? Or is it a mathematical curiosity with no application?\n\nOUTPUT FORMAT — return ONLY valid JSON, no markdown, no commentary:\n{{\"score\": <integer 1-10, overall>, \"novelty\": <1-10>, \"correctness\": <1-10>, \"fusion\": <1-10>, \"utility\": <1-10>, \"verdict\": \"<one brutal sentence>\", \"bright_spot\": \"<one thing that is actually interesting if anything, or null>\", \"is_survivor\": <true if score>=6 else false>}}\n";
fn score_of(v: &Value) -> Result<f64, OrganelleError> {
    let score = v
        .as_f64()
        .filter(|f| f.is_finite() && f.fract() == 0.0 && (1.0..=10.0).contains(f))
        .ok_or_else(|| err("score must be an integer 1..10"))?;
    Ok(score)
}

/// Wave105: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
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
fn cap_chars(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 char cap")));
    }
    Ok(())
}

fn valid_result(v: &Value) -> bool {
    let Ok(score) = score_of(&v["score"]) else {
        return false;
    };
    for k in ["novelty", "correctness", "fusion", "utility"] {
        if let Some(x) = v.get(k) {
            if score_of(x).is_err() {
                return false;
            }
        }
    }
    for k in ["verdict", "bright_spot"] {
        if let Some(x) = v.get(k) {
            // Wave105: verdict text was unbounded in decision/parse.
            if !x.is_null() && x.as_str().is_none_or(|s| s.chars().count() > 4096) {
                return false;
            }
        }
    }
    if let Some(f) = v.get("is_survivor") {
        if f.as_bool() != Some(score >= 6.0) {
            return false;
        }
    }
    true
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "prompt" => {
            check_fields(input, &["code"])?;
            let raw_code = text_of(input, "code")?;
            cap_chars(&raw_code, "code")?;
            if raw_code.trim().is_empty() {
                return Err(err("code must be non-blank"));
            }
            let code: String = raw_code.chars().take(3000).collect();
            Ok(serde_json::json!({"model": "llama-3.3-70b-versatile",
                "temperature": 0.3, "max_tokens": 300,
                "prompt": ADVERSARIAL_PROMPT.replace("{{", "{").replace("}}", "}")
                    .replace("{code}", &code)}))
        }
        "parse_response" => {
            check_fields(input, &["content"])?;
            cap_chars(&text_of(input, "content")?, "content")?;
            let raw = text_of(input, "content")?
                .trim()
                .replace("```json", "")
                .replace("```", "")
                .trim()
                .to_string();
            match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() && valid_result(&v) => {
                    Ok(serde_json::json!({"ok": true, "result": v}))
                }
                _ => Ok(serde_json::json!({"ok": false, "result": Value::Null})),
            }
        }
        "decision" => {
            check_fields(input, &["result"])?;
            let r = &input["result"];
            if !r.is_object() {
                return Err(err("result object required"));
            }
            let score = score_of(&r["score"])?;
            let survivor = score >= 6.0;
            if let Some(flag) = r.get("is_survivor") {
                let flag = flag
                    .as_bool()
                    .ok_or_else(|| err("is_survivor must be a boolean"))?;
                if flag != survivor {
                    return Err(err("is_survivor contradicts score>=6 rule"));
                }
            }
            // Optional subfields validated when present, win or lose:
            // mistyped novelty/verdict/gen/name must not be ignored.
            for k in ["novelty", "correctness", "fusion", "utility"] {
                if let Some(x) = r.get(k) {
                    score_of(x)?;
                }
            }
            for k in ["verdict", "bright_spot"] {
                if let Some(x) = r.get(k) {
                    if !x.is_null() && x.as_str().is_none_or(|s| s.chars().count() > 4096) {
                        return Err(err(format!("{k} must be a string (<=4096 chars) or null")));
                    }
                }
            }
            if let Some(g) = r.get("gen") {
                g.as_u64()
                    .ok_or_else(|| err("gen required (non-negative integer)"))?;
            }
            if let Some(n) = r.get("name") {
                let n = n.as_str().ok_or_else(|| err("name required (string)"))?;
                if n.chars().count() > 4096 {
                    return Err(err("name exceeds 4096 cap"));
                }
            }
            let dst = if survivor {
                let gen = r["gen"]
                    .as_u64()
                    .ok_or_else(|| err("gen required (non-negative integer)"))?;
                let name = r["name"]
                    .as_str()
                    .ok_or_else(|| err("name required (string)"))?;
                if name.is_empty()
                    || !name
                        .bytes()
                        .next()
                        .is_some_and(|b| b.is_ascii_alphanumeric())
                    || name.contains("..")
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                {
                    return Err(err("name must be a safe file stem"));
                }
                Value::String(format!("gen{gen}_{name}"))
            } else {
                Value::Null
            };
            Ok(serde_json::json!({"survivor": survivor, "score": score,
                "dst": dst}))
        }
        "leaderboard" => {
            check_fields(input, &["results", "generated_at"])?;
            // Optional stamp first: mistyped optional not masked by
            // missing/malformed results.
            if let Some(g) = input.get("generated_at") {
                if g.as_str().is_none_or(|s| !canonical(s)) {
                    return Err(err("generated_at must be a non-blank string"));
                }
            }
            let results = input["results"]
                .as_array()
                .ok_or_else(|| err("results array required"))?;
            cap_len(results.len(), "results")?;
            // Wave105: total payload budget on borrowed strings before
            // per-entry serialization/cloning/sorting.
            {
                fn est(v: &Value) -> usize {
                    match v {
                        Value::String(s) => s.len(),
                        Value::Array(a) => a.iter().map(est).sum::<usize>() + a.len(),
                        Value::Object(o) => {
                            o.iter().map(|(k, x)| k.len() + est(x)).sum::<usize>() + o.len()
                        }
                        _ => 8,
                    }
                }
                let mut budget = 10_000_000usize;
                for r in results {
                    budget = budget
                        .checked_sub(est(r))
                        .ok_or_else(|| err("results: total payload budget exceeded"))?;
                }
            }
            for r in results {
                if !r.is_object() {
                    return Err(err("results entries must be objects"));
                }
                score_of(&r["score"])?;
                if !valid_result(r) {
                    return Err(err("results entries must be valid results"));
                }
                if serde_json::to_string(r)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 4096
                {
                    return Err(err("results entry exceeds 4096 payload cap"));
                }
            }
            let mut survivors: Vec<Value> = results
                .iter()
                .filter(|r| r["score"].as_f64().unwrap_or(0.0) >= 6.0)
                .cloned()
                .collect();
            // Python sort(key=-score): stable.
            survivors.sort_by(|a, b| {
                b["score"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
                    .unwrap()
            });
            let rate = 100.0 * survivors.len() as f64 / (results.len().max(1)) as f64;
            Ok(serde_json::json!({
                "total_evaluated": results.len(),
                "survivors": survivors.len(),
                "survival_rate": format!("{rate:.1}%"),
                "top_10": survivors.iter().take(10).cloned().collect::<Vec<_>>(),
                "generated_at": input["generated_at"]}))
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
        name: "gauntlet".to_string(),
        codon: "gu".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq gauntlet adversarial annealing kernel (scripts/groq_gauntlet.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "prompt".to_string(),
                description: "Adversarial prompt, code truncated to 3000 chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"code":{"type":"string","maxLength":1000000}},"required":["code"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "parse_response".to_string(),
                description: "Strip fences and parse score JSON".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"content":{"type":"string","maxLength":1000000}},"required":["content"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "decision".to_string(),
                description: "Survivor decision for one result".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"result":{"type":"object","properties":{"score":{"type":"integer","minimum":1,"maximum":10},"novelty":{"type":"integer","minimum":1,"maximum":10},"correctness":{"type":"integer","minimum":1,"maximum":10},"fusion":{"type":"integer","minimum":1,"maximum":10},"utility":{"type":"integer","minimum":1,"maximum":10},"verdict":{"maxLength":4096},"bright_spot":{"maxLength":4096},"is_survivor":{"type":"boolean"},"gen":{"type":"integer","minimum":0},"name":{"type":"string","maxLength":4096}}}},"required":["result"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "leaderboard".to_string(),
                description: "Survivors, survival rate, top 10".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"results":{"type":"array","maxItems":100000,"items":{"type":"object","properties":{"score":{"type":"integer","minimum":1,"maximum":10},"verdict":{"maxLength":4096},"bright_spot":{"maxLength":4096}}}},"generated_at":{"type":"string","minLength":1,"maxLength":4096}},"required":["results"]}),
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
