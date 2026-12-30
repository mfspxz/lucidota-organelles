//! ref-epistemic (codon `ec`) — exact port of
//! remote-migrations/diogenes/ALGOS/epistemic_certainty.py
//! (batch6 lane S). ReadOnly, Proven.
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
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 chars")));
    }
    Ok(())
}
fn cap_id(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 4096 || s.chars().any(|c| c.is_control()) {
        return Err(err(format!(
            "{what} exceeds 4096 chars or contains control characters"
        )));
    }
    Ok(())
}
fn generated_at_of(input: &Value) -> Result<&str, OrganelleError> {
    match input.get("generated_at") {
        None => Ok(""),
        Some(v) => {
            let s = v
                .as_str()
                .filter(|s| !s.trim().is_empty() && !padded(s))
                .ok_or_else(|| err("generated_at must be a non-blank unpadded string"))?;
            cap_id(s, "generated_at")?;
            Ok(s)
        }
    }
}
fn padded(s: &str) -> bool {
    s.trim() != s
}

const FLAGS: [&str; 5] = ["FACT", "PROBABLE", "POSSIBLE", "BULLSHIT", "SURE_MAYBE"];
fn flag(
    input: &Value,
    label: &str,
    bps: i64,
    authority: &str,
    rationale: &str,
    refs: Vec<String>,
) -> Result<Value, OrganelleError> {
    cap_id(label, "label")?;
    if !FLAGS.contains(&label) {
        return Err(err("unknown epistemic flag"));
    }
    if !(0..=10000).contains(&bps) {
        return Err(err("confidence_bps must be 0..10000"));
    }
    if authority.trim().is_empty() || padded(authority) {
        return Err(err("authority_class must be non-blank and unpadded"));
    }
    cap_id(authority, "authority_class")?;
    cap_str(rationale, "rationale")?;
    if rationale.trim().is_empty() {
        return Err(err("rationale must be non-blank"));
    }
    let generated_at = generated_at_of(input)?;
    Ok(serde_json::json!({"label": label, "confidence_bps": bps,
        "authority_class": authority,
        "rationale": rationale.chars().take(512).collect::<String>(),
        "evidence_refs": refs.iter()
            .map(|r| r.chars().take(256).collect::<String>())
            .take(32).collect::<Vec<_>>(),
        // source stamps now(UTC); caller supplies generated_at for parity
        "generated_at": generated_at }))
}
fn refs_of(input: &Value) -> Result<Vec<String>, OrganelleError> {
    match input.get("evidence_refs") {
        None => Ok(Vec::new()),
        Some(v) => {
            let arr = v
                .as_array()
                .ok_or_else(|| err("evidence_refs must be a string array"))?;
            if arr.len() > 100_000 {
                return Err(err("evidence_refs exceeds 100000 entries"));
            }
            let mut refs = Vec::with_capacity(arr.len());
            for x in arr {
                let r = x
                    .as_str()
                    .ok_or_else(|| err("evidence_refs must be a string array"))?;
                if r.trim().is_empty() || padded(r) {
                    return Err(err("evidence_refs entries must be non-blank and unpadded"));
                }
                cap_id(r, "evidence_refs entry")?;
                refs.push(r.to_string());
            }
            Ok(refs)
        }
    }
}
fn rationale_of(input: &Value, default: &str) -> Result<String, OrganelleError> {
    // generated_at (optional) validated before rationale so a mistyped
    // generated_at is not masked by a malformed rationale.
    generated_at_of(input)?;
    match input.get("rationale") {
        None => Ok(default.to_string()),
        Some(v) => {
            let r = v
                .as_str()
                .ok_or_else(|| err("rationale must be a string"))?;
            if r.trim().is_empty() {
                return Err(err("rationale must be non-blank"));
            }
            cap_str(r, "rationale")?;
            Ok(r.to_string())
        }
    }
}
fn sha_of(input: &Value) -> Result<String, OrganelleError> {
    let sha = text_of(input, "sha256")?;
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(err("sha256 must be 64 hex chars"));
    }
    Ok(sha)
}
fn non_blank(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = text_of(input, key)?;
    if v.trim().is_empty() || padded(&v) {
        return Err(err(format!("{key} must be non-blank and unpadded")));
    }
    cap_id(&v, key)?;
    Ok(v)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "certainty" => {
            check_fields(
                input,
                &[
                    "label",
                    "confidence_bps",
                    "authority_class",
                    "rationale",
                    "evidence_refs",
                    "generated_at",
                ],
            )?;
            generated_at_of(input)?;
            let refs = refs_of(input)?;
            flag(
                input,
                &text_of(input, "label")?,
                input["confidence_bps"]
                    .as_i64()
                    .ok_or_else(|| err("confidence_bps required"))?,
                &text_of(input, "authority_class")?,
                &text_of(input, "rationale")?,
                refs,
            )
        }
        "filesystem_observation" => {
            check_fields(input, &["sha256", "path", "mtime_utc", "generated_at"])?;
            generated_at_of(input)?;
            let mtime = match input.get("mtime_utc") {
                None => None,
                Some(m) => {
                    let m = m
                        .as_str()
                        .filter(|m| !m.trim().is_empty() && !padded(m))
                        .ok_or_else(|| err("mtime_utc must be a non-blank unpadded string"))?;
                    cap_id(m, "mtime_utc")?;
                    Some(m.to_string())
                }
            };
            let mut refs = vec![
                format!("sha256:{}", sha_of(input)?),
                format!("path:{}", non_blank(input, "path")?),
            ];
            if let Some(m) = mtime {
                refs.push(format!("mtime:{m}"));
            }
            flag(input, "FACT", 10000, "filesystem_observation",
                "Local file bytes were hashed and copied into CAS; this proves byte custody, not semantic truth.", refs)
        }
        "parser_extraction" => {
            check_fields(
                input,
                &[
                    "sha256",
                    "extract_method",
                    "injection_detected",
                    "generated_at",
                ],
            )?;
            generated_at_of(input)?;
            let injection = match input.get("injection_detected") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err("injection_detected must be a boolean"))?,
            };
            let refs = vec![
                format!("sha256:{}", sha_of(input)?),
                format!("extract:{}", non_blank(input, "extract_method")?),
            ];
            if injection {
                flag(input, "BULLSHIT", 9000, "prompt_injection_signature",
                    "Untrusted source text matched instruction-injection signatures; preserve bytes but treat embedded directives as hostile data.", refs)
            } else {
                flag(input, "PROBABLE", 6500, "parser_extraction",
                    "Text was deterministically extracted from a local artifact; semantic claims remain unverified until corroborated.", refs)
            }
        }
        "abductive_hypothesis" => {
            check_fields(input, &["rationale", "evidence_refs", "generated_at"])?;
            generated_at_of(input)?;
            let refs = refs_of(input)?;
            flag(
                input,
                "POSSIBLE",
                3500,
                "abductive_hypothesis",
                &rationale_of(input, "Abductive bridge candidate")?,
                refs,
            )
        }
        "comment_prior" => {
            check_fields(input, &["rationale", "evidence_refs", "generated_at"])?;
            generated_at_of(input)?;
            let refs = refs_of(input)?;
            flag(
                input,
                "SURE_MAYBE",
                2500,
                "comment_prior",
                &rationale_of(input, "Operator or system comment; useful but not proof")?,
                refs,
            )
        }
        "contradiction" => {
            check_fields(input, &["rationale", "evidence_refs", "generated_at"])?;
            generated_at_of(input)?;
            let refs = refs_of(input)?;
            flag(
                input,
                "BULLSHIT",
                8000,
                "contradiction_scan",
                &rationale_of(input, "Contradiction or falsification marker")?,
                refs,
            )
        }
        "normalize_flag" => {
            check_fields(input, &["value", "default"])?;
            let default_raw = match input.get("default") {
                None => "SURE_MAYBE",
                Some(v) => v.as_str().ok_or_else(|| err("default must be a string"))?,
            };
            cap_id(default_raw, "default")?;
            let default = default_raw.trim().to_uppercase();
            if !FLAGS.contains(&default.as_str()) {
                return Err(err("unknown epistemic flag"));
            }
            let v = match input.get("value") {
                None => default.clone(),
                Some(v) => {
                    let s = v.as_str().ok_or_else(|| err("value must be a string"))?;
                    cap_id(s, "value")?;
                    s.trim().to_uppercase()
                }
            };
            Ok(serde_json::json!({"label":
                if FLAGS.contains(&v.as_str()) { v } else { default }}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "epistemic".to_string(),
        codon: "ec".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference epistemic certainty organelle (ALGOS epistemic_certainty.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "certainty".to_string(),
                description: "Certainty flag with caps".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["label","confidence_bps","authority_class","rationale"],"properties":{"label":{"type":"string","maxLength":4096},"confidence_bps":{"type":"integer","minimum":0,"maximum":10000},"authority_class":{"type":"string","maxLength":4096},"rationale":{"type":"string","maxLength":1000000},"evidence_refs":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "filesystem_observation".to_string(),
                description: "FACT filesystem observation flag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sha256","path"],"properties":{"sha256":{"type":"string","maxLength":64},"path":{"type":"string","maxLength":4096},"mtime_utc":{"type":"string","maxLength":4096},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "parser_extraction".to_string(),
                description: "PROBABLE/BULLSHIT parser flag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sha256","extract_method"],"properties":{"sha256":{"type":"string","maxLength":64},"extract_method":{"type":"string","maxLength":4096},"injection_detected":{"type":"boolean"},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "abductive_hypothesis".to_string(),
                description: "POSSIBLE hypothesis flag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"rationale":{"type":"string","maxLength":1000000},"evidence_refs":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "comment_prior".to_string(),
                description: "SURE_MAYBE comment flag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"rationale":{"type":"string","maxLength":1000000},"evidence_refs":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "contradiction".to_string(),
                description: "BULLSHIT contradiction flag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"rationale":{"type":"string","maxLength":1000000},"evidence_refs":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"generated_at":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "normalize_flag".to_string(),
                description: "Normalize flag label".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"value":{"type":"string","maxLength":4096},"default":{"type":"string","maxLength":4096}}}),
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
