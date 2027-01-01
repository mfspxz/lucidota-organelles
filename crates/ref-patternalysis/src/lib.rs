//! ref-patternalysis (codon `pa`) — port of remote-migrations/diogenes/scripts/groq_patternalysis.py (A67)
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

/// Wave139: extended invisible set (variation selectors incl.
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
/// Wave139: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave139: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
    // Wave139: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
    // Wave139: missing vs null vs mistyped distinct.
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

const NOISE: [&str; 6] = [
    "BOOKS/",
    "tests/poison_drop/",
    "KNOWLEDGE_LIBRARY/",
    ".claw/sessions/",
    "/__pycache__/",
    "07_SURFACES/",
];
const LENSES: [(&str, &str); 20] = [
    ("Severity & volume", "Real ROT/STENCH/WHIFF mix; what kind of bullshit dominates."),
    ("False-positive rate", "How much is the audit's OWN noise/hallucination; characterize the false-positive patterns."),
    ("Swallowed exceptions", "Map silent-failure sites (except: pass/return None); rank by risk."),
    ("Undefined/dead references", "Real functional bugs: missing functions, broken calls, undefined names."),
    ("Theater by subsystem", "Which directories concentrate fake-done; name the worst offenders."),
    ("Status-claim theater", "Hardcoded OK / GO_ROUTE_OK / writes_performed:false style fake-success."),
    ("TODO/FIXME in load-bearing paths", "Separate real incomplete critical work from noise."),
    ("Config/paths pointing nowhere", "Dangling paths, dead endpoints, missing files referenced."),
    ("Duplicated/drifted logic", "Forked code that has drifted out of sync."),
    ("Legacy/corpse code", "Retired/legacy code still referenced from live paths."),
    ("Naming-integrity drift", "Names/docstrings that contradict actual behavior."),
    ("Receipts/claims without effect", "Proof-theater: claims of done with no real effect."),
    ("GONN spine integrity", "Risks specifically to custody/queue/gate/graph-promotion correctness."),
    ("Highest-leverage fixes", "The few fixes that would kill the most findings."),
    ("Quick wins", "Cheap one-line fixes worth doing immediately."),
    ("Systemic root causes", "The handful of root causes behind many findings."),
    ("What's NOT bullshit", "False alarms to confidently dismiss."),
    ("Rust/PG/Python placement", "Per the law (data->Postgres, stable->Rust, volatile->Python): what should move where."),
    ("Test/coverage gaps", "Coverage gaps implied by the findings."),
    ("Executive verdict", "One paragraph: real theater %, and overall honesty of the system.")
];
const SYS: &str = "You are a ruthless senior code-quality analyst reviewing bullshit-audit findings (format 'file: finding') from a self-built AI system called LUCIDOTA. Analyze ONLY through the requested lens. Be concrete, cite real files, no fluff, 4-7 tight bullets. If the findings themselves are noise/false-positive under this lens, say so plainly.";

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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "digest" => {
            check_fields(input, &["rows"])?;
            let rows_v = field(input, "rows")?;
            let rows = rows_v
                .as_array()
                .ok_or_else(|| err(format!("rows: expected array, got {}", shape(rows_v))))?;
            cap_len(rows.len(), "rows")?;
            // Missing/non-string file/finding silently became "".
            // Wave104: total row-text budget on borrowed strings.
            let mut budget = 10_000_000usize;
            for (ri, r) in rows.iter().enumerate() {
                // Row extra fields (severity/line/...) pass through untouched.
                // Wave104: canonical identity; a bidi/invisible
                // lookalike file evaded the NOISE filter.
                // Wave139: element context; missing/null/mistyped distinct.
                if !r.is_object() {
                    return Err(err(format!(
                        "rows[{ri}]: expected object, got {}",
                        shape(r)
                    )));
                }
                let file_v = r
                    .get("file")
                    .ok_or_else(|| err(format!("rows[{ri}].file: missing required field")))?;
                let file_s = file_v.as_str().ok_or_else(|| {
                    err(format!(
                        "rows[{ri}].file: expected string, got {}",
                        shape(file_v)
                    ))
                })?;
                if !canonical(file_s) {
                    return Err(err(format!(
                        "rows[{ri}].file: non-blank unpadded canonical string required"
                    )));
                }
                let finding_v = r
                    .get("finding")
                    .ok_or_else(|| err(format!("rows[{ri}].finding: missing required field")))?;
                let finding_s = finding_v.as_str().ok_or_else(|| {
                    err(format!(
                        "rows[{ri}].finding: expected string, got {}",
                        shape(finding_v)
                    ))
                })?;
                if finding_s.trim().is_empty() {
                    return Err(err(format!(
                        "rows[{ri}].finding: non-blank string required"
                    )));
                }
                cap_chars(r["finding"].as_str().unwrap_or(""), "finding")?;
                let text_len = r["file"].as_str().map_or(0, str::len)
                    + r["finding"].as_str().map_or(0, str::len);
                budget = budget
                    .checked_sub(text_len)
                    .ok_or_else(|| err("total row text exceeds 10000000 budget"))?;
            }
            let real: Vec<&Value> = rows
                .iter()
                .filter(|r| {
                    let f = r["file"].as_str().unwrap_or("");
                    !NOISE.iter().any(|n| f.contains(n))
                })
                .collect();
            let digest = real
                .iter()
                .map(|r| {
                    let finding = r["finding"].as_str().unwrap_or("");
                    let collapsed = finding.split_whitespace().collect::<Vec<_>>().join(" ");
                    let truncated: String = collapsed.chars().take(140).collect();
                    format!("{}: {}", r["file"].as_str().unwrap_or(""), truncated)
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(
                serde_json::json!({"raw_count": rows.len(), "real_count": real.len(),
                "digest": digest}),
            )
        }
        "lenses" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({"lenses": LENSES.iter()
            .map(|l| serde_json::json!({"title": l.0, "prompt": l.1}))
            .collect::<Vec<_>>() }))
        }
        "payload" => {
            check_fields(input, &["lens_index", "real_count", "digest"])?;
            // Type-validate every field before range/consistency checks so a
            // mistyped digest is not masked by a bad lens_index.
            let digest = text_of(input, "digest")?;
            let lens_v = field(input, "lens_index")?;
            let i = lens_v.as_u64().ok_or_else(|| {
                err(format!(
                    "lens_index: expected non-negative integer, got {}",
                    shape(lens_v)
                ))
            })? as usize;
            let rc_v = field(input, "real_count")?;
            let real_count = rc_v.as_u64().ok_or_else(|| {
                err(format!(
                    "real_count: expected non-negative integer, got {}",
                    shape(rc_v)
                ))
            })?;
            let (t, p) = LENSES
                .get(i)
                .ok_or_else(|| err("lens_index out of range"))?;
            cap_chars(&digest, "digest")?;
            if real_count > 100_000 {
                return Err(err("real_count exceeds 100000 cap"));
            }
            if (real_count == 0) != digest.trim().is_empty() {
                return Err(err("digest must be non-empty iff real_count > 0"));
            }
            Ok(
                serde_json::json!({"model": "llama-3.3-70b-versatile", "temperature": 0.2,
                "max_tokens": 650, "messages": [
                    {"role": "system", "content": SYS},
                    {"role": "user", "content": format!("LENS: {t}\n{p}\n\nFINDINGS ({}):\n{}",
                        real_count, digest)}]}),
            )
        }
        // call() retry loop: 7 attempts; HTTP 429/403/503 sleep 4*(attempt+1),
        // other HTTP fails immediately, transport error sleeps 3.
        "retry_policy" => {
            check_fields(input, &["attempt", "status"])?;
            // Status validated before attempt so a mistyped status is not
            // masked by a missing attempt.
            let status = match input.get("status") {
                None => return Err(err("status required (HTTP code or null)")),
                Some(v) if v.is_null() => None,
                Some(v) => Some(v.as_i64().filter(|c| (100..=599).contains(c)).ok_or_else(
                    || {
                        err(format!(
                            "status: expected HTTP code integer or null, got {}",
                            shape(v)
                        ))
                    },
                )?),
            };
            let attempt_v = field(input, "attempt")?;
            let attempt = attempt_v.as_u64().ok_or_else(|| {
                err(format!(
                    "attempt: expected non-negative integer, got {}",
                    shape(attempt_v)
                ))
            })?;
            if attempt >= 7 {
                return Ok(serde_json::json!({"action": "fail",
                    "result": "(lens failed: exhausted retries)"}));
            }
            match status {
                Some(429) | Some(403) | Some(503) => Ok(serde_json::json!({
                    "action": "retry", "sleep_secs": 4 * (attempt + 1)})),
                Some(code) => Ok(serde_json::json!({"action": "fail",
                    "result": format!("(lens failed: HTTP {code})")})),
                None => Ok(serde_json::json!({"action": "retry", "sleep_secs": 3})),
            }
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
        name: "patternalysis".to_string(),
        codon: "pa".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq patternalysis lens/digest kernel (scripts/groq_patternalysis.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "digest".to_string(),
                description: "Noise-filter findings and build digest".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"rows":{"type":"array","maxItems":100000,"description":"handler-enforced: 10000000 total row-text budget, extra row fields pass through","items":{"type":"object","properties":{"file":{"type":"string","minLength":1,"maxLength":4096},"finding":{"type":"string","minLength":1,"maxLength":1000000}},"required":["file","finding"]}}},"required":["rows"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "lenses".to_string(),
                description: "The 20 analysis lenses".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat payload for one lens".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"lens_index":{"type":"integer","minimum":0,"maximum":19},"real_count":{"type":"integer","minimum":0,"maximum":100000},"digest":{"type":"string","maxLength":1000000}},"required":["lens_index", "real_count", "digest"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "retry_policy".to_string(),
                description: "429/403/503 retry sleep policy".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"attempt":{"type":"integer","minimum":0,"description":"handler-enforced: >=7 exhausted"},"status":{"minimum":100,"maximum":599,"description":"integer or null (HTTP code or transport error)"}},"required":["attempt", "status"]}),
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
