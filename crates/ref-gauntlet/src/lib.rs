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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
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
fn score_named(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    v.as_f64()
        .filter(|f| f.is_finite() && f.fract() == 0.0 && (1.0..=10.0).contains(f))
        .ok_or_else(|| {
            err(format!(
                "{what}: expected integer score 1..10, got {}",
                shape(v)
            ))
        })
}
fn score_of(v: &Value) -> Result<f64, OrganelleError> {
    let score = v
        .as_f64()
        .filter(|f| f.is_finite() && f.fract() == 0.0 && (1.0..=10.0).contains(f))
        .ok_or_else(|| err("score must be an integer 1..10"))?;
    Ok(score)
}

/// Wave141: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave141: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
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
    if v.as_object().is_some_and(|o| {
        o.keys().any(|k| {
            ![
                "score",
                "novelty",
                "correctness",
                "fusion",
                "utility",
                "verdict",
                "bright_spot",
                "is_survivor",
                "gen",
                "name",
            ]
            .contains(&k.as_str())
        })
    }) {
        return false;
    }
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
/// Wave141: duplicate object keys in caller-supplied JSON text were
/// silently last-wins; reject them at any depth.
struct StrictValue(Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {}",
                            echo(&k)
                        )));
                    }
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}
fn parse_strict(s: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str::<StrictValue>(s).map(|StrictValue(v)| v)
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
            match parse_strict(&raw) {
                Ok(v) if v.is_object() && valid_result(&v) => {
                    Ok(serde_json::json!({"ok": true, "result": v}))
                }
                _ => Ok(serde_json::json!({"ok": false, "result": Value::Null})),
            }
        }
        "decision" => {
            check_fields(input, &["result"])?;
            let r = field(input, "result")?;
            if !r.is_object() {
                return Err(err(format!("result: expected object, got {}", shape(r))));
            }
            check_fields(
                r,
                &[
                    "score",
                    "novelty",
                    "correctness",
                    "fusion",
                    "utility",
                    "verdict",
                    "bright_spot",
                    "is_survivor",
                    "gen",
                    "name",
                ],
            )
            .map_err(|e| err(format!("result: {}", e.message)))?;
            let score_v = r
                .get("score")
                .ok_or_else(|| err("result.score: missing required field"))?;
            let score = score_named(score_v, "result.score")?;
            let survivor = score >= 6.0;
            if let Some(flag) = r.get("is_survivor") {
                let flag = flag.as_bool().ok_or_else(|| {
                    err(format!(
                        "result.is_survivor: expected boolean, got {}",
                        shape(flag)
                    ))
                })?;
                if flag != survivor {
                    return Err(err("is_survivor contradicts score>=6 rule"));
                }
            }
            // Optional subfields validated when present, win or lose:
            // mistyped novelty/verdict/gen/name must not be ignored.
            for k in ["novelty", "correctness", "fusion", "utility"] {
                if let Some(x) = r.get(k) {
                    score_named(x, &format!("result.{k}"))?;
                }
            }
            for k in ["verdict", "bright_spot"] {
                if let Some(x) = r.get(k) {
                    if !x.is_null() && x.as_str().is_none_or(|s| s.chars().count() > 4096) {
                        return Err(err(format!(
                            "result.{k}: expected string (<=4096 chars) or null, got {}",
                            shape(x)
                        )));
                    }
                }
            }
            if let Some(g) = r.get("gen") {
                g.as_u64().ok_or_else(|| {
                    err(format!(
                        "result.gen: expected non-negative integer, got {}",
                        shape(g)
                    ))
                })?;
            }
            if let Some(n) = r.get("name") {
                let n = n.as_str().ok_or_else(|| {
                    err(format!("result.name: expected string, got {}", shape(n)))
                })?;
                if n.chars().count() > 4096 {
                    return Err(err("name exceeds 4096 cap"));
                }
            }
            let dst = if survivor {
                let gen_v = r
                    .get("gen")
                    .ok_or_else(|| err("result.gen: missing required field for survivor"))?;
                let gen = gen_v.as_u64().ok_or_else(|| {
                    err(format!(
                        "result.gen: expected non-negative integer, got {}",
                        shape(gen_v)
                    ))
                })?;
                let name_v = r
                    .get("name")
                    .ok_or_else(|| err("result.name: missing required field for survivor"))?;
                let name = name_v.as_str().ok_or_else(|| {
                    err(format!(
                        "result.name: expected string, got {}",
                        shape(name_v)
                    ))
                })?;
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
                    return Err(err("result.name must be a safe file stem"));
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
                    return Err(err(format!(
                        "generated_at: expected canonical generated_at string, got {}",
                        shape(g)
                    )));
                }
            }
            let results_v = field(input, "results")?;
            let results = results_v
                .as_array()
                .ok_or_else(|| err(format!("results: expected array, got {}", shape(results_v))))?;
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
            for (ri, r) in results.iter().enumerate() {
                if !r.is_object() {
                    return Err(err(format!(
                        "results[{ri}]: expected object, got {}",
                        shape(r)
                    )));
                }
                check_fields(
                    r,
                    &[
                        "score",
                        "novelty",
                        "correctness",
                        "fusion",
                        "utility",
                        "verdict",
                        "bright_spot",
                        "is_survivor",
                        "gen",
                        "name",
                    ],
                )
                .map_err(|e| err(format!("results[{ri}]: {}", e.message)))?;
                let sv = r
                    .get("score")
                    .ok_or_else(|| err(format!("results[{ri}].score: missing required field")))?;
                score_named(sv, &format!("results[{ri}].score"))?;
                if !valid_result(r) {
                    return Err(err(format!("results[{ri}] must be a valid result")));
                }
                if serde_json::to_string(r)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 4096
                {
                    return Err(err(format!("results[{ri}] exceeds 4096 payload cap")));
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
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "parse_response".to_string(),
                description: "Strip fences and parse score JSON".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"content":{"description":"duplicate keys in content rejected; unknown result fields rejected","type":"string","maxLength":1000000}},"required":["content"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decision".to_string(),
                description: "Survivor decision for one result".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"result":{"description":"unknown result fields rejected; is_survivor must equal score>=6; gen and safe file stem name required for survivors","type":"object","additionalProperties":false,"properties":{"score":{"type":"integer","minimum":1,"maximum":10},"novelty":{"type":"integer","minimum":1,"maximum":10},"correctness":{"type":"integer","minimum":1,"maximum":10},"fusion":{"type":"integer","minimum":1,"maximum":10},"utility":{"type":"integer","minimum":1,"maximum":10},"verdict":{"description":"string or null","type":"string","maxLength":4096},"bright_spot":{"description":"string or null","type":"string","maxLength":4096},"is_survivor":{"type":"boolean"},"gen":{"type":"integer","minimum":0},"name":{"description":"safe file stem","type":"string","maxLength":4096}}}},"required":["result"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "leaderboard".to_string(),
                description: "Survivors, survival rate, top 10".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"results":{"description":"10000000 total results payload; unknown result fields rejected","type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"properties":{"score":{"type":"integer","minimum":1,"maximum":10},"novelty":{"type":"integer","minimum":1,"maximum":10},"correctness":{"type":"integer","minimum":1,"maximum":10},"fusion":{"type":"integer","minimum":1,"maximum":10},"utility":{"type":"integer","minimum":1,"maximum":10},"is_survivor":{"description":"is_survivor must equal score>=6","type":"boolean"},"gen":{"type":"integer","minimum":0},"name":{"description":"safe file stem","type":"string","maxLength":4096},"verdict":{"description":"string or null","type":"string","maxLength":4096},"bright_spot":{"description":"string or null","type":"string","maxLength":4096}}}},"generated_at":{"description":"canonical generated_at","type":"string","minLength":1,"maxLength":4096}},"required":["results"]}),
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
