//! Reference organelle: evidence-gate (codon `ev`).
//!
//! The anti-overclaim evidence gate, harvested BY COPY from
//! pt-forged (`~/workspace/full-send/projects/pt-crypto-infra/
//! app/pt-forged/src/`): `lib.rs` (9 lines, kept byte-identical as
//! `forged.rs`) and `evidence_gate.rs` (215 lines, kept
//! byte-identical under `forged/evidence_gate.rs`). The project
//! tree keeps its own code; this crate is the composable organelle
//! form. This file adds only re-exports and organelle glue.
//!
//! [`gate`] classifies a claim ([`classify_claim`]) and its status
//! ([`classify_status`]) and admits or blocks the pair with named
//! blockers, producing the [`GateVerdict`] "THE ORACLE consumes".
//! The crate contains no signing or attestation code — verdict
//! provenance is documentary here; `ref-verified-context` is the
//! wiring that signs verdicts with a `ref-keystore` key.
//!
//! Pure API: [`gate`], [`classify_claim`], [`classify_status`],
//! [`GateVerdict`], [`ClaimClass`], [`StatusClass`].

mod forged;

pub use forged::*;

/// Bound gate (wave-2 row 31): the string lint in [`gate`] is not
/// evidence. Admission additionally requires the decision to be bound
/// to a claim id, a named scope, and a schema revision — all non-empty.
/// Promotion beyond this lint still requires host-resolved evidence
/// (lucidota-core gate::evaluate_resolved); this never manufactures it.
pub fn gate_bound(
    claim_id: &str,
    scope: &str,
    schema_revision: &str,
    claim_text: &str,
    status: &str,
    schema_recognized: bool,
) -> GateVerdict {
    let mut v = gate(claim_text, status, schema_recognized);
    for (name, value) in [
        ("missing_claim_id", claim_id),
        ("missing_scope", scope),
        ("missing_schema_revision", schema_revision),
    ] {
        if value.trim().is_empty() {
            v.blockers.push(name.into());
        }
    }
    v.admitted = v.blockers.is_empty();
    v
}

#[cfg(test)]
mod bound_tests {
    use super::*;

    #[test]
    fn bound_scoped_claim_admits() {
        let v = gate_bound(
            "claim-1",
            "golden path",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            true,
        );
        assert!(v.admitted, "{:?}", v.blockers);
    }

    #[test]
    fn unbound_claim_blocked_even_with_verified_status() {
        // Negative control: VERIFIED text + no binding = blocked.
        let v = gate_bound(
            "",
            "",
            "",
            "golden path regression gate passes",
            "VERIFIED",
            true,
        );
        assert!(!v.admitted);
        assert!(v.blockers.iter().any(|b| b == "missing_claim_id"));
        assert!(v.blockers.iter().any(|b| b == "missing_scope"));
        assert!(v.blockers.iter().any(|b| b == "missing_schema_revision"));
    }

    #[test]
    fn broad_claim_with_verified_status_still_blocked() {
        let v = gate_bound(
            "claim-2",
            "everything",
            "schema/3",
            "the whole system is 100% production ready",
            "VERIFIED",
            true,
        );
        assert!(!v.admitted);
    }

    #[test]
    fn case_variant_status_does_not_bypass() {
        let v = gate_bound(
            "claim-3",
            "golden path",
            "schema/3",
            "golden path regression gate passes",
            "Verified",
            true,
        );
        assert!(!v.admitted);
    }
}

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde_json::Value;
    use std::sync::Arc;

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "evidence-gate".to_string(),
            codon: "ev".to_string(),
            version: "1.0.0".to_string(),
            description: "anti-overclaim claim/status evidence gate producing GateVerdicts (pt-forged harvest)".to_string(),
            contracts: vec![Contract {
                op: "gate".to_string(),
                description: "admit or block a (claim, status) pair, with named blockers".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "required": ["claim", "status", "claim_id", "scope", "schema_revision"],
                    "properties": {
                        "claim": {"type": "string"},
                        "status": {"type": "string"},
                        "claim_id": {"type": "string"},
                        "scope": {"type": "string"},
                        "schema_revision": {"type": "string"},
                        "schema_recognized": {"type": "boolean"}
                    }
                }),
                mutation_class: None,
                required_capability: None,
            }],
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

    pub struct EvidenceGate {
        manifest: OrganelleManifest,
    }

    pub fn organelle() -> Arc<dyn Organelle> {
        Arc::new(EvidenceGate {
            manifest: manifest(),
        })
    }

    impl Organelle for EvidenceGate {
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
            let s = |k: &str| input[k].as_str().unwrap_or("").to_string();
            match op {
                "gate" => {
                    // Fail closed: absent schema_recognized is NOT
                    // recognized (was unwrap_or(true) — caller-asserted).
                    let verdict = super::gate_bound(
                        &s("claim_id"),
                        &s("scope"),
                        &s("schema_revision"),
                        &s("claim"),
                        &s("status"),
                        input["schema_recognized"].as_bool().unwrap_or(false),
                    );
                    Ok(serde_json::to_value(&verdict)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?)
                }
                _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
