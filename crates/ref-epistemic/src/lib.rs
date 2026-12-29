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
        .map(|r| f64_list(r))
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

const FLAGS: [&str; 5] = ["FACT", "PROBABLE", "POSSIBLE", "BULLSHIT", "SURE_MAYBE"];
fn flag(
    input: &Value,
    label: &str,
    bps: i64,
    authority: &str,
    rationale: &str,
    refs: Vec<String>,
) -> Result<Value, OrganelleError> {
    if !FLAGS.contains(&label) {
        return Err(err(format!("unknown epistemic flag: {label:?}")));
    }
    if !(0..=10000).contains(&bps) {
        return Err(err("confidence_bps must be 0..10000"));
    }
    Ok(serde_json::json!({"label": label, "confidence_bps": bps,
        "authority_class": authority,
        "rationale": rationale.chars().take(512).collect::<String>(),
        "evidence_refs": refs.iter()
            .map(|r| r.chars().take(256).collect::<String>())
            .take(32).collect::<Vec<_>>(),
        // source stamps now(UTC); caller supplies generated_at for parity
        "generated_at": input["generated_at"].as_str().unwrap_or("") }))
}
fn refs_of(input: &Value) -> Vec<String> {
    input["evidence_refs"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| v.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "certainty" => flag(
            input,
            &text_of(input, "label")?,
            input["confidence_bps"]
                .as_i64()
                .ok_or_else(|| err("confidence_bps required"))?,
            &text_of(input, "authority_class")?,
            &text_of(input, "rationale")?,
            refs_of(input),
        ),
        "filesystem_observation" => {
            let mut refs = vec![
                format!("sha256:{}", text_of(input, "sha256")?),
                format!("path:{}", text_of(input, "path")?),
            ];
            if let Some(m) = input["mtime_utc"].as_str() {
                refs.push(format!("mtime:{m}"));
            }
            flag(input, "FACT", 10000, "filesystem_observation",
                "Local file bytes were hashed and copied into CAS; this proves byte custody, not semantic truth.", refs)
        }
        "parser_extraction" => {
            let refs = vec![
                format!("sha256:{}", text_of(input, "sha256")?),
                format!("extract:{}", text_of(input, "extract_method")?),
            ];
            if input["injection_detected"].as_bool().unwrap_or(false) {
                flag(input, "BULLSHIT", 9000, "prompt_injection_signature",
                    "Untrusted source text matched instruction-injection signatures; preserve bytes but treat embedded directives as hostile data.", refs)
            } else {
                flag(input, "PROBABLE", 6500, "parser_extraction",
                    "Text was deterministically extracted from a local artifact; semantic claims remain unverified until corroborated.", refs)
            }
        }
        "abductive_hypothesis" => flag(
            input,
            "POSSIBLE",
            3500,
            "abductive_hypothesis",
            input["rationale"]
                .as_str()
                .unwrap_or("Abductive bridge candidate"),
            refs_of(input),
        ),
        "comment_prior" => flag(
            input,
            "SURE_MAYBE",
            2500,
            "comment_prior",
            input["rationale"]
                .as_str()
                .unwrap_or("Operator or system comment; useful but not proof"),
            refs_of(input),
        ),
        "contradiction" => flag(
            input,
            "BULLSHIT",
            8000,
            "contradiction_scan",
            input["rationale"]
                .as_str()
                .unwrap_or("Contradiction or falsification marker"),
            refs_of(input),
        ),
        "normalize_flag" => {
            let default = input["default"].as_str().unwrap_or("SURE_MAYBE");
            let v = input["value"].as_str().unwrap_or(default).to_uppercase();
            Ok(serde_json::json!({"label":
                if FLAGS.contains(&v.as_str()) { v } else { default.into() }}))
        }
        _ => Err(err(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["label", "confidence_bps", "authority_class", "rationale"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "filesystem_observation".to_string(),
                description: "FACT filesystem observation flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["sha256", "path"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "parser_extraction".to_string(),
                description: "PROBABLE/BULLSHIT parser flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["sha256", "extract_method"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "abductive_hypothesis".to_string(),
                description: "POSSIBLE hypothesis flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "comment_prior".to_string(),
                description: "SURE_MAYBE comment flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "contradiction".to_string(),
                description: "BULLSHIT contradiction flag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "normalize_flag".to_string(),
                description: "Normalize flag label".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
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
