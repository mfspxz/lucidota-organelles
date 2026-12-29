//! Membrane adapter (codon `tw`) over the real twotier policy library:
//! ops call `route_tier` / `decide_escalation` / `escalated_brief`
//! directly. No reimplementation. Registry row 253.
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
fn b(input: &Value, k: &str) -> bool {
    input[k].as_bool().unwrap_or(false)
}
fn s(input: &Value, k: &str) -> String {
    input[k].as_str().unwrap_or("").to_string()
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
        _ => return Err(err(format!("unknown reason {name}"))),
    })
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "route" => {
            let profile = TaskProfile {
                task_class: s(input, "task_class"),
                multi_step_reasoning: b(input, "multi_step_reasoning"),
                adversarial_verification: b(input, "adversarial_verification"),
                novel_problem_class: b(input, "novel_problem_class"),
                task_id: s(input, "task_id"),
            };
            let d = crate::route_tier(&profile);
            Ok(serde_json::json!({"tier": d.tier.as_str(), "reason": d.reason.as_str()}))
        }
        "escalate" => {
            let outcome = AttemptOutcome {
                status: match s(input, "status").as_str() {
                    "error" => AttemptStatus::Error,
                    "success" | "" => AttemptStatus::Success,
                    other => return Err(err(format!("unknown status {other}"))),
                },
                confidence: input.get("confidence").and_then(|v| v.as_f64()),
                verifier: match input.get("verifier").and_then(|v| v.as_str()) {
                    None => None,
                    Some("accept") => Some(VerifierVerdict::Accept),
                    Some("reject") => Some(VerifierVerdict::Reject),
                    Some("not_run") => Some(VerifierVerdict::NotRun),
                    Some(other) => return Err(err(format!("unknown verifier {other}"))),
                },
                escalation_depth: input["escalation_depth"].as_u64().unwrap_or(0) as u32,
                failure_note: input
                    .get("failure_note")
                    .and_then(|v| v.as_str())
                    .map(|x| x.to_string()),
            };
            let config = EscalationConfig {
                confidence_threshold: input["confidence_threshold"].as_f64().unwrap_or(0.5),
                max_escalations: input["max_escalations"].as_u64().unwrap_or(1) as u32,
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
            let original = input["original_brief"]
                .as_str()
                .ok_or_else(|| err("original_brief required"))?;
            let reason = reason_from(&s(input, "reason"))?;
            let note = input.get("failure_note").and_then(|v| v.as_str());
            Ok(serde_json::json!({"brief": crate::escalated_brief(original, &reason, note)}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "twotier".to_string(),
        codon: "tw".to_string(),
        version: "0.1.0".to_string(),
        description:
            "Two-tier model routing + failure-triggered escalation policy (registry row 253)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "route".to_string(),
                description: "route task profile to fast/thinking tier with reason".to_string(),
                input_schema: serde_json::json!({"type":"object"}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "escalate".to_string(),
                description: "decide escalation from attempt outcome + config".to_string(),
                input_schema: serde_json::json!({"type":"object"}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "brief".to_string(),
                description: "build escalated re-run brief preserving original verbatim"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["original_brief","reason"]}),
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
