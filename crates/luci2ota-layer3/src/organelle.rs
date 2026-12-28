//! Membrane adapter (codon `l3`) over the vendored luci2ota-layer3
//! default-deny policy (registry row 193, partial): policy
//! validation + permit checks only. The capability-lease broker is
//! deliberately NOT exposed: minting/verifying leases needs a
//! broker secret in host custody (like `wg`/`pl` gated forms), which
//! is an operator provisioning decision, not a wiring fix. No
//! caller-supplied secret is ever accepted here.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::{AllowlistedMcpTool, DefaultDenyPolicy};
use luci2ota_core::PrincipalKind;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn policy(input: &Value) -> Result<DefaultDenyPolicy, OrganelleError> {
    serde_json::from_value(
        input
            .get("policy")
            .cloned()
            .ok_or_else(|| err("policy required"))?,
    )
    .map_err(|e| err(format!("policy: {e}")))
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "policy_validate" => {
            let p = policy(input)?;
            match p.validate() {
                Ok(()) => Ok(json!({"valid": true, "subject": p.subject})),
                Err(e) => {
                    Ok(json!({"valid": false, "subject": p.subject, "reason": e.to_string()}))
                }
            }
        }
        "policy_permits" => {
            let p = policy(input)?;
            p.validate().map_err(|e| err(e.to_string()))?;
            let tool: Option<AllowlistedMcpTool> = match input.get("tool") {
                Some(t) => {
                    Some(serde_json::from_value(t.clone()).map_err(|e| err(format!("tool: {e}")))?)
                }
                None => None,
            };
            Ok(json!({
                "permits_tool": tool.map(|t| p.permits_tool(t)),
                "permits_partition": input["partition"].as_str().map(|x| p.permits_partition(x)),
            }))
        }
        "deny_all" => {
            let subject = input["subject"].as_str().unwrap_or("unassigned-agent");
            let principal: PrincipalKind = match input.get("principal") {
                Some(v) => {
                    serde_json::from_value(v.clone()).map_err(|e| err(format!("principal: {e}")))?
                }
                None => PrincipalKind::DelegatedAgent,
            };
            let p = DefaultDenyPolicy::deny_all(subject, principal);
            Ok(serde_json::to_value(p).map_err(|e| err(e.to_string()))?)
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

fn contract(op: &str, description: &str) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: json!({"type": "object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-layer3".to_string(),
        codon: "l3".to_string(),
        version: "0.1.0".to_string(),
        description: "luci2ota layer3 default-deny policy validation + permit checks; lease broker not exposed pending secret custody (registry row 193 partial)".to_string(),
        contracts: vec![
            contract("policy_validate", "fail-closed default-deny policy invariant validation"),
            contract("policy_permits", "tool/partition permit checks under a validated policy"),
            contract("deny_all", "construct the zero-permission deny-all policy for a subject/principal"),
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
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
    fn deny_all_permits_nothing_and_bad_policy_rejected() {
        let p = handle_op("deny_all", &json!({"subject": "agent-1"})).unwrap();
        let v = handle_op("policy_validate", &json!({"policy": p})).unwrap();
        assert_eq!(v["valid"], true);
        let permits = handle_op(
            "policy_permits",
            &json!({"policy": p, "tool": "search_partition", "partition": "x"}),
        )
        .unwrap();
        assert_eq!(permits["permits_tool"], false);
        assert_eq!(permits["permits_partition"], false);
        let mut bad = p.clone();
        bad["allow_raw_shell"] = json!(true);
        assert_eq!(
            handle_op("policy_validate", &json!({"policy": bad})).unwrap()["valid"],
            false
        );
        assert!(handle_op("nope", &json!({})).is_err());
    }
}
