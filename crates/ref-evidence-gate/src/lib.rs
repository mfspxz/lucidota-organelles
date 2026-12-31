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
    // Wave89: oversized claim text is not fed whole to the regex
    // lint, and the status echo in blockers is bounded/masked.
    let claim_capped: String = claim_text.chars().take(100_001).collect();
    let mut v = gate(&claim_capped, status, schema_recognized);
    for b in &mut v.blockers {
        if let Some(rest) = b.strip_prefix("unrecognized_status:") {
            let echo: String = rest
                .chars()
                .take(64)
                .map(|c| if c.is_control() { '?' } else { c })
                .collect();
            *b = format!("unrecognized_status:{echo}");
        }
    }
    if claim_text.len() > 100_000 {
        v.blockers.push("claim_too_large".into());
    }
    if status.len() > 256 {
        v.blockers.push("status_too_large".into());
    }
    for (name, value) in [
        ("claim_id", claim_id),
        ("scope", scope),
        ("schema_revision", schema_revision),
    ] {
        if value.trim().is_empty() {
            v.blockers.push(format!("missing_{name}"));
        } else if value.trim() != value
            || value.len() > 4096
            || value
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}'))
        {
            // Wave89: padded/control/invisible/oversized binding
            // identities would never match the enrolled binding.
            v.blockers.push(format!("invalid_{name}"));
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
                    "additionalProperties": false,
                    "properties": {
                        "claim": {"type": "string", "maxLength": 100000},
                        "status": {"type": "string", "maxLength": 256},
                        "claim_id": {"type": "string", "maxLength": 4096},
                        "scope": {"type": "string", "maxLength": 4096},
                        "schema_revision": {"type": "string", "maxLength": 4096},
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
            match op {
                "gate" => {
                    // Wave89: unknown/mistyped/missing fields were
                    // silently defaulted to ""/false (direct handle
                    // bypasses the host schema gate).
                    let obj = input
                        .as_object()
                        .ok_or_else(|| OrganelleError::failed("gate input must be an object"))?;
                    for k in obj.keys() {
                        if !matches!(
                            k.as_str(),
                            "claim"
                                | "status"
                                | "claim_id"
                                | "scope"
                                | "schema_revision"
                                | "schema_recognized"
                        ) {
                            let echo: String = k
                                .chars()
                                .take(64)
                                .map(|c| if c.is_control() { '?' } else { c })
                                .collect();
                            return Err(OrganelleError::failed(format!(
                                "unknown field \"{echo}\" for op gate"
                            )));
                        }
                    }
                    let s = |k: &str| -> Result<String, OrganelleError> {
                        input[k].as_str().map(|v| v.to_string()).ok_or_else(|| {
                            OrganelleError::failed(format!("missing string field \"{k}\""))
                        })
                    };
                    let schema_recognized = match input.get("schema_recognized") {
                        None => false,
                        Some(v) => v.as_bool().ok_or_else(|| {
                            OrganelleError::failed("schema_recognized must be a boolean")
                        })?,
                    };
                    // Fail closed: absent schema_recognized is NOT
                    // recognized (was unwrap_or(true) — caller-asserted).
                    let verdict = super::gate_bound(
                        &s("claim_id")?,
                        &s("scope")?,
                        &s("schema_revision")?,
                        &s("claim")?,
                        &s("status")?,
                        schema_recognized,
                    );
                    Ok(serde_json::to_value(&verdict)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?)
                }
                _ => Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    op.chars()
                        .take(64)
                        .map(|c| if c.is_control() { '?' } else { c })
                        .collect::<String>()
                ))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
