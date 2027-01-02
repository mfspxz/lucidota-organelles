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

use crate::{echo, AllowlistedMcpTool, DefaultDenyPolicy};
use luci2ota_core::PrincipalKind;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field \"{}\"", echo(k))));
        }
    }
    Ok(())
}
fn policy(input: &Value) -> Result<DefaultDenyPolicy, OrganelleError> {
    // Wave157: missing vs null vs mistyped named distinctly, incl.
    // present-null policy fields serde would mask.
    let raw = field(input, "policy")?;
    let raw_obj = raw
        .as_object()
        .ok_or_else(|| err(format!("policy must be an object, got {}", shape(raw))))?;
    for key in [
        "subject",
        "principal",
        "allow_raw_shell",
        "allow_raw_credentials",
        "allow_operator_key_access",
        "allow_cas_mutation",
        "allow_network_egress",
        "readable_partitions",
        "allowlisted_tools",
        "wasmi_fuel_limit",
    ] {
        match raw_obj.get(key) {
            None => return Err(err(format!("policy {key}: missing required field"))),
            Some(v) if v.is_null() => {
                return Err(err(format!("policy {key} must not be null, got null")))
            }
            _ => {}
        }
    }
    // Shape-cap before cloning the whole policy value.
    if let Some(parts) = raw.get("readable_partitions").and_then(|v| v.as_array()) {
        if parts.len() > 1024 {
            return Err(err("readable_partitions exceeds 1024 entries"));
        }
    }
    // Wave122: same pre-clone cap for tools (8 variants exist).
    if let Some(tools) = raw.get("allowlisted_tools").and_then(|v| v.as_array()) {
        if tools.len() > 8 {
            return Err(err("allowlisted_tools exceeds 8 entries"));
        }
    }
    // Wave122: serde errors echo unknown fields/variants whole.
    serde_json::from_value(raw.clone())
        .map_err(|e| err(format!("policy: {}", echo(&e.to_string()))))
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "policy_validate" => {
            check_fields(input, &["policy"])?;
            let p = policy(input)?;
            // Wave122: an invalid subject is echoed bounded/masked,
            // never whole; a valid subject is canonical (<=256
            // bytes, invisible-free) and returned exact.
            match p.validate() {
                Ok(()) => Ok(json!({"valid": true, "subject": p.subject})),
                Err(e) => Ok(json!({
                    "valid": false,
                    "subject": echo(&p.subject),
                    "reason": e.to_string()
                })),
            }
        }
        "policy_permits" => {
            check_fields(input, &["policy", "tool", "partition"])?;
            let p = policy(input)?;
            p.validate().map_err(|e| err(e.to_string()))?;
            let tool: Option<AllowlistedMcpTool> = match input.get("tool") {
                Some(t) if !t.is_string() => {
                    return Err(err(format!("tool must be a string, got {}", shape(t))))
                }
                Some(t) => Some(
                    serde_json::from_value(t.clone())
                        .map_err(|e| err(format!("tool: {}", echo(&e.to_string()))))?,
                ),
                None => None,
            };
            // Wave88: mistyped partition silently became null.
            let partition = match input.get("partition") {
                None => None,
                Some(Value::String(s)) => Some(p.permits_partition(s)),
                Some(v) => {
                    return Err(err(format!("partition must be a string, got {}", shape(v))))
                }
            };
            Ok(json!({
                "permits_tool": tool.map(|t| p.permits_tool(t)),
                "permits_partition": partition,
            }))
        }
        "deny_all" => {
            check_fields(input, &["subject", "principal"])?;
            // Wave88: mistyped subject silently became the default
            // identity; absent subject keeps the documented default.
            let subject = match input.get("subject") {
                None => "unassigned-agent",
                Some(Value::String(s)) => s.as_str(),
                Some(v) => return Err(err(format!("subject must be a string, got {}", shape(v)))),
            };
            let principal: PrincipalKind = match input.get("principal") {
                Some(v) if !v.is_string() => {
                    return Err(err(format!("principal must be a string, got {}", shape(v))))
                }
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| err(format!("principal: {}", echo(&e.to_string()))))?,
                None => PrincipalKind::DelegatedAgent,
            };
            let p = DefaultDenyPolicy::deny_all(subject, principal);
            p.validate().map_err(|e| err(e.to_string()))?;
            Ok(serde_json::to_value(p).map_err(|e| err(e.to_string()))?)
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

fn contract(op: &str, description: &str) -> Contract {
    // Wave122: the policy schema was a bare {"type":"object"} and
    // tool/principal were untyped strings; declare the exact
    // policy shape and the enum sets the handler accepts.
    let policy_schema = json!({
    "type":"object","additionalProperties":false,
    "required":["subject","principal","allow_raw_shell","allow_raw_credentials",
        "allow_operator_key_access","allow_cas_mutation","allow_network_egress",
        "readable_partitions","allowlisted_tools","wasmi_fuel_limit"],
    "properties":{
        "subject":{"type":"string","minLength":1,"maxLength":256},
        "principal":{"enum":["operator","delegated_agent","system_service","untrusted_origin"]},
        "allow_raw_shell":{"type":"boolean"},
        "allow_raw_credentials":{"type":"boolean"},
        "allow_operator_key_access":{"type":"boolean"},
        "allow_cas_mutation":{"type":"boolean"},
        "allow_network_egress":{"type":"boolean"},
        "readable_partitions":{"type":"array","maxItems":1024,
            "items":{"type":"string","minLength":1,"maxLength":256}},
        "allowlisted_tools":{"type":"array","maxItems":8,
            "items":{"enum":["drop_evidence","search_partition","lookup_entity",
                "workflow_status","queue_for_operator","verify_receipt",
                "docs_lookup","graph_analyze"]}},
        "wasmi_fuel_limit":{"type":"integer","minimum":0,"maximum":1000000000000i64}
    }});
    let input_schema = match op {
        "policy_validate" => json!({"type":"object","required":["policy"],
            "additionalProperties":false,"properties":{"policy":policy_schema}}),
        "policy_permits" => json!({"type":"object","required":["policy"],
            "additionalProperties":false,"properties":{
                "policy":policy_schema,
                "tool":{"enum":["drop_evidence","search_partition","lookup_entity",
                    "workflow_status","queue_for_operator","verify_receipt",
                    "docs_lookup","graph_analyze"]},
                "partition":{"type":"string","maxLength":256}}}),
        _ => json!({"type":"object","additionalProperties":false,"properties":{
            "subject":{"type":"string","minLength":1,"maxLength":256},
            "principal":{"enum":["operator","delegated_agent","system_service","untrusted_origin"]}}}),
    };
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema,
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
        description: "luci2ota layer3 default-deny policy validation + permit checks; lease broker not exposed pending secret custody (registry row 193 partial); strict input: missing/null/mistyped fields named by shape, extended invisible characters rejected in identities and masked in error echoes".to_string(),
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
