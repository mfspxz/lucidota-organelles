//! ref-guards as a native organelle (`dk`, registry rows 281/288):
//! the decision kernel's pure, secret-free primitives behind the host
//! membrane — clause-set digest pinning, op digest + effect policy,
//! JSON-Logic predicate evaluation, taint authorization rule.
//!
//! Deliberately NOT exposed: packet mint/verify, MintGrant, PacketKey,
//! taint mints, proof-ledger records. Those need host secrets or
//! custody and stay host-side; a membrane caller gets digests and
//! policy evaluation over its own caller-supplied data only.
//! Every op is bounded and fail-closed, ReadOnly, no state/paths/caps.
use crate::packet::{
    clause_set_digest, genesis_clause_set_digest, op_digest, valid_clause_set_digest,
    AuthorityClass, Effect,
};
use crate::predicate;
use crate::resource::Op;
use crate::taint::{can_authorize, ActionClass, Source};
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

const MAX_ARTIFACT_BYTES: usize = 65_536;
const MAX_JSON_BYTES: usize = 65_536;
const MAX_STR: usize = 4096;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn bounded_str<'a>(v: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let s = v[key]
        .as_str()
        .ok_or_else(|| err(format!("{key}: string required")))?;
    if s.len() > MAX_STR {
        return Err(err(format!("{key}: exceeds {MAX_STR} bytes")));
    }
    Ok(s)
}
fn authority_name(a: AuthorityClass) -> &'static str {
    match a {
        AuthorityClass::ModelDraft => "ModelDraft",
        AuthorityClass::System => "System",
        AuthorityClass::Policy => "Policy",
        AuthorityClass::Operator => "Operator",
    }
}
fn parse_effect(s: &str) -> Result<Effect, OrganelleError> {
    Ok(match s {
        "Read" => Effect::Read,
        "ReceiptWrite" => Effect::ReceiptWrite,
        "Enqueue" => Effect::Enqueue,
        "GraphCandidate" => Effect::GraphCandidate,
        "GraphMaterialize" => Effect::GraphMaterialize,
        "Export" => Effect::Export,
        "ExternalMessage" => Effect::ExternalMessage,
        "Destructive" => Effect::Destructive,
        _ => return Err(err(format!("effect: unknown {s}"))),
    })
}
fn parse_op(v: &Value) -> Result<Op, OrganelleError> {
    let kind = bounded_str(v, "kind")?;
    Ok(match kind {
        "Read" => Op::Read {
            path: bounded_str(v, "path")?.to_string(),
        },
        "Write" => Op::Write {
            path: bounded_str(v, "path")?.to_string(),
            bytes: v["bytes"]
                .as_u64()
                .ok_or_else(|| err("op.bytes: u64 required"))?,
            digest: bounded_str(v, "digest")?.to_string(),
        },
        "Delete" => Op::Delete {
            path: bounded_str(v, "path")?.to_string(),
        },
        "Call" => Op::Call {
            name: bounded_str(v, "name")?.to_string(),
        },
        "Inject" => Op::Inject {
            actor: bounded_str(v, "actor")?.to_string(),
            digest: bounded_str(v, "digest")?.to_string(),
        },
        _ => return Err(err(format!("op.kind: unknown {kind}"))),
    })
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "clause_digest" => {
            let c = input["constraints"]
                .as_str()
                .ok_or_else(|| err("constraints: string required"))?;
            let p = input["predicates"]
                .as_str()
                .ok_or_else(|| err("predicates: string required"))?;
            if c.len() > MAX_ARTIFACT_BYTES || p.len() > MAX_ARTIFACT_BYTES {
                return Err(err("clause artifacts exceed bound"));
            }
            let digest = clause_set_digest(c.as_bytes(), p.as_bytes());
            Ok(json!({"digest": digest,
                "valid_shape": valid_clause_set_digest(&digest),
                "is_genesis": digest == genesis_clause_set_digest(),
                "constraints_bytes": c.len(), "predicates_bytes": p.len()}))
        }
        "genesis_digest" => {
            let digest = genesis_clause_set_digest();
            Ok(json!({"digest": digest, "valid_shape": valid_clause_set_digest(&digest)}))
        }
        "op_digest" => {
            let action = bounded_str(input, "action")?;
            if action.is_empty() {
                return Err(err("action: non-empty required"));
            }
            let effect = parse_effect(bounded_str(input, "effect")?)?;
            let rop = parse_op(&input["op"])?;
            Ok(json!({"digest": op_digest(action, effect, &rop),
                "effect": format!("{effect:?}"),
                "min_authority": authority_name(effect.min_authority()),
                "min_authority_rank": effect.min_authority() as u8,
                "covers_op": effect.covers(&rop)}))
        }
        "predicate_eval" => {
            let expr = input.get("expr").ok_or_else(|| err("expr required"))?;
            let data = input.get("data").cloned().unwrap_or(Value::Null);
            if expr.to_string().len() > MAX_JSON_BYTES || data.to_string().len() > MAX_JSON_BYTES {
                return Err(err("expr/data exceed bound"));
            }
            let result = predicate::eval(expr, &data).map_err(err)?;
            Ok(json!({"result": result, "truthy": predicate::truthy(&result)}))
        }
        "taint_authorize" => {
            let source = match bounded_str(input, "source")? {
                "Operator" => Source::Operator,
                "VerifiedTool" => Source::VerifiedTool,
                "Retrieved" => Source::Retrieved,
                "Untrusted" => Source::Untrusted,
                s => return Err(err(format!("source: unknown {s}"))),
            };
            let action = match bounded_str(input, "action")? {
                "Read" => ActionClass::Read,
                "Write" => ActionClass::Write,
                "Privileged" => ActionClass::Privileged,
                s => return Err(err(format!("action: unknown {s}"))),
            };
            // Rule evaluation over a claimed source class only; this
            // mints no provenance and authorizes nothing by itself.
            Ok(json!({"can_authorize": can_authorize(source, action),
                "source": format!("{source:?}"), "action": format!("{action:?}")}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "decision-kernel".to_string(),
        codon: "dk".to_string(),
        version: "1.0.0".to_string(),
        description: "Decision kernel pure primitives (rows 281/288): clause-set digest pinning, op digest + effect min-authority/covers, JSON-Logic predicate eval, taint authorization rule. No mint/verify/secrets/proof-ledger surface.".to_string(),
        contracts: vec![
            Contract { op: "clause_digest".to_string(), description: "clause-set digest over exact constraints/predicates artifact bytes".to_string(), input_schema: json!({"type":"object","required":["constraints","predicates"]}), mutation_class: None, required_capability: None },
            Contract { op: "genesis_digest".to_string(), description: "genesis (empty compiled artifacts) clause-set digest".to_string(), input_schema: json!({"type":"object"}), mutation_class: None, required_capability: None },
            Contract { op: "op_digest".to_string(), description: "op digest + effect min_authority + covers_op".to_string(), input_schema: json!({"type":"object","required":["action","effect","op"]}), mutation_class: None, required_capability: None },
            Contract { op: "predicate_eval".to_string(), description: "JSON-Logic predicate evaluation, fail-closed".to_string(), input_schema: json!({"type":"object","required":["expr"]}), mutation_class: None, required_capability: None },
            Contract { op: "taint_authorize".to_string(), description: "taint containment rule: can source class authorize action class".to_string(), input_schema: json!({"type":"object","required":["source","action"]}), mutation_class: None, required_capability: None },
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
    fn genesis_matches_empty_artifacts() {
        let g = handle_op("genesis_digest", &json!({})).unwrap();
        let c = handle_op(
            "clause_digest",
            &json!({"constraints": "{\"base\":{\"constraints\":[]},\"log\":[]}\n",
                    "predicates": "{}\n"}),
        )
        .unwrap();
        assert_eq!(g["digest"], c["digest"]);
        assert_eq!(c["is_genesis"], true);
        let other = handle_op(
            "clause_digest",
            &json!({"constraints": "{}\n", "predicates": "{}\n"}),
        )
        .unwrap();
        assert_eq!(other["is_genesis"], false);
        assert_ne!(other["digest"], g["digest"]);
    }
    #[test]
    fn op_digest_policy() {
        let o = handle_op(
            "op_digest",
            &json!({"action": "read-doc", "effect": "Read",
                    "op": {"kind": "Read", "path": "docs/a.md"}}),
        )
        .unwrap();
        assert_eq!(o["min_authority"], "ModelDraft");
        assert_eq!(o["covers_op"], true);
        let d = handle_op(
            "op_digest",
            &json!({"action": "wipe", "effect": "Destructive",
                    "op": {"kind": "Delete", "path": "docs/a.md"}}),
        )
        .unwrap();
        assert_eq!(d["min_authority"], "Operator");
        assert_ne!(o["digest"], d["digest"]);
    }
    #[test]
    fn predicate_and_taint() {
        let o = handle_op(
            "predicate_eval",
            &json!({"expr": {">": [{"var": "n"}, 2]}, "data": {"n": 3}}),
        )
        .unwrap();
        assert_eq!(o["truthy"], true);
        assert!(handle_op("predicate_eval", &json!({"expr": {"bogus_op": [1]}})).is_err());
        let t = handle_op(
            "taint_authorize",
            &json!({"source": "Untrusted", "action": "Privileged"}),
        )
        .unwrap();
        assert_eq!(t["can_authorize"], false);
        let t2 = handle_op(
            "taint_authorize",
            &json!({"source": "Operator", "action": "Privileged"}),
        )
        .unwrap();
        assert_eq!(t2["can_authorize"], true);
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("mint", &json!({})).is_err());
        assert!(handle_op("clause_digest", &json!({"constraints": 1})).is_err());
        assert!(handle_op(
            "op_digest",
            &json!({"action": "x", "effect": "Nope", "op": {"kind": "Read", "path": "p"}})
        )
        .is_err());
        assert!(handle_op(
            "taint_authorize",
            &json!({"source": "Root", "action": "Read"})
        )
        .is_err());
    }
}
