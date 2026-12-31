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

/// Wave104: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "digest" => {
            check_fields(input, &["rows"])?;
            let rows = input["rows"]
                .as_array()
                .ok_or_else(|| err("rows array required"))?;
            cap_len(rows.len(), "rows")?;
            // Missing/non-string file/finding silently became "".
            // Wave104: total row-text budget on borrowed strings.
            let mut budget = 10_000_000usize;
            for r in rows {
                // Row extra fields (severity/line/...) pass through untouched.
                // Wave104: canonical identity; a bidi/invisible
                // lookalike file evaded the NOISE filter.
                let file_ok = r["file"].as_str().is_some_and(canonical);
                let finding_ok = r["finding"].as_str().is_some_and(|s| !s.trim().is_empty());
                if !r.is_object() || !file_ok || !finding_ok {
                    return Err(err(
                        "each row requires non-blank unpadded file and non-blank finding",
                    ));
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
            let i = input["lens_index"]
                .as_u64()
                .ok_or_else(|| err("lens_index required"))? as usize;
            let real_count = input["real_count"]
                .as_u64()
                .ok_or_else(|| err("real_count required (non-negative integer)"))?;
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
                Some(v) => Some(
                    v.as_i64()
                        .filter(|c| (100..=599).contains(c))
                        .ok_or_else(|| err("status must be an HTTP code or null"))?,
                ),
            };
            let attempt = input["attempt"]
                .as_u64()
                .ok_or_else(|| err("attempt required (non-negative integer)"))?;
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object","properties":{"file":{"type":"string","minLength":1,"maxLength":4096},"finding":{"type":"string","minLength":1,"maxLength":1000000}},"required":["file","finding"]}}},"required":["rows"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "lenses".to_string(),
                description: "The 20 analysis lenses".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat payload for one lens".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"lens_index":{"type":"integer","minimum":0,"maximum":19},"real_count":{"type":"integer","minimum":0,"maximum":100000},"digest":{"type":"string","maxLength":1000000}},"required":["lens_index", "real_count", "digest"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "retry_policy".to_string(),
                description: "429/403/503 retry sleep policy".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"attempt":{"type":"integer","minimum":0},"status":{"minimum":100,"maximum":599}},"required":["attempt", "status"]}),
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
