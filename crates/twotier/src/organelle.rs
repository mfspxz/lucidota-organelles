//! Membrane adapter (codon `tw`) over the real twotier policy library:
//! ops call `route_tier` / `decide_escalation` / `escalated_brief`
//! directly. No reimplementation. Registry row 253.
//!
//! Wave156: the adapter was lenient everywhere — unknown fields
//! ignored, mistyped fields silently defaulted, `escalation_depth` /
//! `max_escalations` cast u64->u32 so 2^32 wrapped to 0 and bypassed
//! the escalation budget, confidence/threshold outside [0,1] accepted
//! as policy. Present fields are now validated by shape and range;
//! absent optional fields keep their documented defaults.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

use crate::{
    AttemptOutcome, AttemptStatus, EscalationConfig, EscalationDecision, EscalationReason,
    TaskProfile, VerifierVerdict,
};

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
/// Wave156: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave156: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind silent defaults.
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
/// Optional identity string: absent = default; present must be a
/// string without invisible/control chars (padding stays tolerated
/// where the policy is case/whitespace tolerant).
fn opt_identity(input: &Value, key: &str) -> Result<Option<String>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
            if s.chars().count() > 4096 || s.chars().any(invisible) {
                return Err(err(format!(
                    "{key} must be at most 4096 chars without invisible/control characters"
                )));
            }
            Ok(Some(s.to_string()))
        }
    }
}
/// Optional content string: data, not identity (invisibles allowed).
fn opt_content(input: &Value, key: &str) -> Result<Option<String>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => Ok(Some(
            v.as_str()
                .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?
                .to_string(),
        )),
    }
}
fn opt_bool(input: &Value, key: &str) -> Result<bool, OrganelleError> {
    match input.get(key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}
fn opt_prob(input: &Value, key: &str) -> Result<Option<f64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            let x = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                err(format!(
                    "{key} must be a finite number in [0,1], got {}",
                    shape(v)
                ))
            })?;
            if !(0.0..=1.0).contains(&x) {
                return Err(err(format!("{key} must be in [0,1], got {x}")));
            }
            Ok(Some(x))
        }
    }
}
/// Wave156 core: u64->u32 cast wrapped 2^32 to 0, bypassing the
/// escalation budget. Bound explicitly at u32::MAX.
fn opt_u32(input: &Value, key: &str, default: u32) -> Result<u32, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|x| *x <= 4294967295)
            .map(|x| x as u32)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be an integer 0..=4294967295, got {}",
                    shape(v)
                ))
            }),
    }
}

fn reason_from(name: &str) -> Result<EscalationReason, OrganelleError> {
    Ok(match name {
        "execution_failure" => EscalationReason::ExecutionFailure,
        "verifier_rejection" => EscalationReason::VerifierRejection,
        "budget_exhausted" => EscalationReason::BudgetExhausted,
        "clean_pass" => EscalationReason::CleanPass,
        "low_confidence" => EscalationReason::LowConfidence {
            confidence: 0.0,
            threshold: 0.5,
        },
        _ => return Err(err(format!("reason unknown value {}", echo(name)))),
    })
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "route" => {
            check_fields(
                input,
                &[
                    "task_class",
                    "multi_step_reasoning",
                    "adversarial_verification",
                    "novel_problem_class",
                    "task_id",
                ],
            )?;
            let profile = TaskProfile {
                task_class: opt_identity(input, "task_class")?.unwrap_or_default(),
                multi_step_reasoning: opt_bool(input, "multi_step_reasoning")?,
                adversarial_verification: opt_bool(input, "adversarial_verification")?,
                novel_problem_class: opt_bool(input, "novel_problem_class")?,
                task_id: opt_identity(input, "task_id")?.unwrap_or_default(),
            };
            let d = crate::route_tier(&profile);
            Ok(serde_json::json!({"tier": d.tier.as_str(), "reason": d.reason.as_str()}))
        }
        "escalate" => {
            check_fields(
                input,
                &[
                    "status",
                    "confidence",
                    "verifier",
                    "escalation_depth",
                    "failure_note",
                    "confidence_threshold",
                    "max_escalations",
                ],
            )?;
            let status = opt_identity(input, "status")?.unwrap_or_default();
            let verifier = opt_identity(input, "verifier")?;
            let outcome = AttemptOutcome {
                status: match status.as_str() {
                    "error" => AttemptStatus::Error,
                    "success" | "" => AttemptStatus::Success,
                    other => return Err(err(format!("status unknown value {}", echo(other)))),
                },
                confidence: opt_prob(input, "confidence")?,
                verifier: match verifier.as_deref() {
                    None => None,
                    Some("accept") => Some(VerifierVerdict::Accept),
                    Some("reject") => Some(VerifierVerdict::Reject),
                    Some("not_run") => Some(VerifierVerdict::NotRun),
                    Some(other) => {
                        return Err(err(format!("verifier unknown value {}", echo(other))))
                    }
                },
                escalation_depth: opt_u32(input, "escalation_depth", 0)?,
                failure_note: opt_content(input, "failure_note")?,
            };
            let config = EscalationConfig {
                confidence_threshold: opt_prob(input, "confidence_threshold")?.unwrap_or(0.5),
                max_escalations: opt_u32(input, "max_escalations", 1)?,
            };
            Ok(match crate::decide_escalation(&outcome, &config) {
                EscalationDecision::Escalate { reason, new_depth } => {
                    serde_json::json!({"decision": "escalate", "reason": reason.as_str(), "new_depth": new_depth})
                }
                EscalationDecision::Stay { reason } => {
                    serde_json::json!({"decision": "stay", "reason": reason.as_str()})
                }
            })
        }
        "brief" => {
            check_fields(input, &["original_brief", "reason", "failure_note"])?;
            let original_v = field(input, "original_brief")?;
            let original = original_v.as_str().ok_or_else(|| {
                err(format!(
                    "original_brief must be a string, got {}",
                    shape(original_v)
                ))
            })?;
            let reason_v = field(input, "reason")?;
            let reason_s = reason_v
                .as_str()
                .ok_or_else(|| err(format!("reason must be a string, got {}", shape(reason_v))))?;
            if reason_s.chars().any(invisible) {
                return Err(err("reason must not contain invisible/control characters"));
            }
            let reason = reason_from(reason_s)?;
            let note = opt_content(input, "failure_note")?;
            Ok(
                serde_json::json!({"brief": crate::escalated_brief(original, &reason, note.as_deref())}),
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
        name: "twotier".to_string(),
        codon: "tw".to_string(),
        version: "0.1.0".to_string(),
        description:
            "Two-tier model routing + failure-triggered escalation policy (registry row 253); escalation depth/max bounded 0..=4294967295 (no u32 wrap); confidence/threshold in [0,1]; identities no invisible/control; missing/null/mistyped fields distinct"
                .to_string(),
        contracts: vec![
            Contract {
                op: "route".to_string(),
                description: "route task profile to fast/thinking tier with reason".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"task_class":{"type":"string","maxLength":4096},"multi_step_reasoning":{"type":"boolean"},"adversarial_verification":{"type":"boolean"},"novel_problem_class":{"type":"boolean"},"task_id":{"type":"string","maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "escalate".to_string(),
                description: "decide escalation from attempt outcome + config; depth/max 0..=4294967295, confidence/threshold in [0,1]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"status":{"type":"string","enum":["success","error",""]},"confidence":{"type":"number","minimum":0,"maximum":1},"verifier":{"type":"string","enum":["accept","reject","not_run"]},"escalation_depth":{"type":"integer","minimum":0,"maximum":4294967295u64},"failure_note":{"type":"string"},"confidence_threshold":{"type":"number","minimum":0,"maximum":1},"max_escalations":{"type":"integer","minimum":0,"maximum":4294967295u64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "brief".to_string(),
                description: "build escalated re-run brief preserving original verbatim"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["original_brief","reason"],"properties":{"original_brief":{"type":"string"},"reason":{"type":"string","enum":["execution_failure","verifier_rejection","budget_exhausted","clean_pass","low_confidence"]},"failure_note":{"type":"string"}}}),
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn route_and_escalate() {
        let o = handle_op("route", &serde_json::json!({"task_class": "reasoning"})).unwrap();
        assert_eq!(o["tier"], "thinking");
        let o = handle_op("route", &serde_json::json!({"task_class": "retrieval"})).unwrap();
        assert_eq!(o["tier"], "fast");
        let o = handle_op("escalate", &serde_json::json!({"status": "error"})).unwrap();
        assert_eq!(o["decision"], "escalate");
        let o = handle_op(
            "escalate",
            &serde_json::json!({"status": "success", "confidence": 0.9}),
        )
        .unwrap();
        assert_eq!(o["decision"], "stay");
    }
    #[test]
    fn brief_preserves_original() {
        let o = handle_op(
            "brief",
            &serde_json::json!(
            {"original_brief": "do the thing", "reason": "execution_failure"}),
        )
        .unwrap();
        assert!(o["brief"].as_str().unwrap().starts_with("do the thing"));
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("escalate", &serde_json::json!({"status": "bogus"})).is_err());
        assert!(handle_op("brief", &serde_json::json!({"reason": "clean_pass"})).is_err());
        assert!(handle_op("nope", &serde_json::json!({})).is_err());
    }
}
