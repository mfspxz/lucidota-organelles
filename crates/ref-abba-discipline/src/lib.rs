//! ref-abba-discipline (codon `ab`) — port of remote-migrations/diogenes/scripts/rfc_claim_discipline_check.py (U15) (batch10 lane AB). ReadOnly, Proven.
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
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

const LENSES: [(&str, &str); 5] = [
    ("claim_state", "Claim-state:"),
    (
        "provenance_count_and_reason",
        "Provenance-count-and-reason:",
    ),
    ("naming_integrity", "Naming-integrity:"),
    ("reuse_before_reinvention", "Reuse-before-reinvention:"),
    (
        "operational_proportionality",
        "Operational-proportionality:",
    ),
];
fn opt_string(input: &Value, key: &str) -> Result<Value, OrganelleError> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(s)) if !s.trim().is_empty() => {
            if s.chars().count() > 4096 {
                return Err(err(format!("{key} exceeds 4096 char cap")));
            }
            // id/path are identities: padded forms must not alias.
            // Wave104: canonical identity; invisible/bidi
            // lookalikes were distinct identities beside plain.
            if (key == "id" || key == "path" || key == "subject_id") && !canonical(s) {
                return Err(err(format!("{key} must be canonical identity")));
            }
            Ok(Value::String(s.clone()))
        }
        Some(Value::String(_)) => Err(err(format!("{key} must be non-blank"))),
        Some(_) => Err(err(format!("{key} must be a string"))),
    }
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "audit" => {
            check_fields(input, &["text", "id", "title", "path", "exists"])?;
            let subject_id = opt_string(input, "id")?;
            let title = opt_string(input, "title")?;
            let path = opt_string(input, "path")?;
            let exists = match input.get("exists") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(err("exists must be a boolean")),
            };
            let text = text_of(input, "text")?;
            cap_chars(&text, "text")?;
            let low = text.to_lowercase();
            let mut present: Vec<&str> = LENSES
                .iter()
                .filter(|(_, p)| low.contains(&p.to_lowercase()))
                .map(|(n, _)| *n)
                .collect();
            present.sort();
            let mut missing: Vec<&str> = LENSES
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| !present.contains(n))
                .collect();
            missing.sort();
            let has_section = text.lines().any(|l| {
                let t = l.trim_start();
                t.starts_with("##")
                    && t[2..].trim_start().starts_with("0.")
                    && t.contains("Claim Discipline")
            });
            let declares = low.contains("abba3^5")
                && low.contains("local operator instruction")
                && low.contains("not an established external");
            Ok(
                serde_json::json!({"subject_id":subject_id,"title":title,"path":path,
   "exists":exists,
   "has_claim_discipline_section":has_section,"declares_abba3_5_local":declares,
   "present_lenses":present,"missing_lenses":missing}),
            )
        }
        "report" => {
            check_fields(input, &["rows", "expected_count"])?;
            let expected = match input.get("expected_count") {
                None | Some(Value::Null) => 20usize,
                Some(v) => v
                    .as_u64()
                    .filter(|n| *n <= 100_000)
                    .ok_or_else(|| err("expected_count must be an integer in 0..=100000"))?
                    as usize,
            };
            let rows = input["rows"].as_array().ok_or_else(|| err("rows array"))?;
            cap_len(rows.len(), "rows")?;
            let known: Vec<&str> = LENSES.iter().map(|(n, _)| *n).collect();
            let mut seen_paths = std::collections::HashSet::new();
            let mut errors = Vec::new();
            // Wave104: total row-path text budget (borrowed).
            let mut budget = 10_000_000usize;
            for r in rows {
                check_fields(
                    r,
                    &[
                        "path",
                        "has_claim_discipline_section",
                        "declares_abba3_5_local",
                        "missing_lenses",
                        "subject_id",
                        "title",
                        "exists",
                        "present_lenses",
                    ],
                )?;
                // Wave104: paths were silently trimmed, aliasing
                // padded forms; canonical identity required.
                let path = r["path"]
                    .as_str()
                    .filter(|s| canonical(s))
                    .ok_or_else(|| err("row path required (canonical string)"))?;
                budget = budget
                    .checked_sub(path.len())
                    .ok_or_else(|| err("total row path text exceeds 10000000 budget"))?;
                // Optional row fields, when present, are validated, not ignored.
                opt_string(r, "subject_id")?;
                opt_string(r, "title")?;
                match r.get("exists") {
                    None | Some(Value::Null) | Some(Value::Bool(_)) => {}
                    Some(_) => return Err(err("exists must be a boolean")),
                }
                if !seen_paths.insert(path.to_string()) {
                    return Err(err("duplicate row path"));
                }
                let has_section = r["has_claim_discipline_section"]
                    .as_bool()
                    .ok_or_else(|| err("has_claim_discipline_section required (boolean)"))?;
                let declares = r["declares_abba3_5_local"]
                    .as_bool()
                    .ok_or_else(|| err("declares_abba3_5_local required (boolean)"))?;
                let missing = str_list(&r["missing_lenses"])?;
                let mut seen_lenses = std::collections::HashSet::new();
                for lens in &missing {
                    if !known.contains(&lens.as_str()) {
                        return Err(err(format!("unknown lens {}", echo(lens))));
                    }
                    if !seen_lenses.insert(lens.clone()) {
                        return Err(err(format!("duplicate lens {}", echo(lens))));
                    }
                }
                if let Some(present) = r.get("present_lenses") {
                    if !present.is_null() {
                        let present = str_list(present)?;
                        let mut seen_present = std::collections::HashSet::new();
                        for lens in &present {
                            if !known.contains(&lens.as_str()) {
                                return Err(err(format!("unknown lens {}", echo(lens))));
                            }
                            if !seen_present.insert(lens.clone()) {
                                return Err(err(format!("duplicate lens {}", echo(lens))));
                            }
                            if missing.contains(lens) {
                                return Err(err(format!(
                                    "lens {} both present and missing",
                                    echo(lens)
                                )));
                            }
                        }
                    }
                }
                if !has_section {
                    errors.push(format!("missing_claim_discipline:{path}"));
                }
                if !declares {
                    errors.push(format!("missing_abba3_5_local_label:{path}"));
                }
                if !missing.is_empty() {
                    errors.push(format!(
                        "missing_required_lenses:{path}:{}",
                        missing.join(",")
                    ));
                }
            }
            Ok(
                serde_json::json!({"schema":"lucidota.rfc_claim_discipline.v1",
   "passed":errors.is_empty()&&rows.len()==expected,
   "operator_audit_label":"ABBA3^5",
   "operator_audit_label_status":"local_operator_instruction_not_external_domain_term",
   "required_lenses":["claim_state","naming_integrity","operational_proportionality","provenance_count_and_reason","reuse_before_reinvention"],
   "subject_rfc_count":rows.len(),"errors":errors}),
            )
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
        name: "abba-discipline".to_string(),
        codon: "ab".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference ABBA claim discipline checker kernels (U15 port)".to_string(),
        contracts: vec![
            Contract {
                op: "audit".to_string(),
                description: "Audit one RFC text for five lenses + section + local label"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000},"id":{"type":"string","minLength":1,"maxLength":4096},"title":{"type":"string","minLength":1,"maxLength":4096},"path":{"type":"string","minLength":1,"maxLength":4096},"exists":{"type":"boolean"}},"required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "report".to_string(),
                description: "Build discipline report from caller-supplied rows".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","minLength":1,"maxLength":4096},"has_claim_discipline_section":{"type":"boolean"},"declares_abba3_5_local":{"type":"boolean"},"missing_lenses":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"present_lenses":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"subject_id":{"type":"string","minLength":1,"maxLength":4096},"title":{"type":"string","minLength":1,"maxLength":4096},"exists":{"type":"boolean"}},"required":["path","has_claim_discipline_section","declares_abba3_5_local","missing_lenses"]}},"expected_count":{"type":"integer","minimum":0,"maximum":100000,"default":20}},"required":["rows"]}),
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
