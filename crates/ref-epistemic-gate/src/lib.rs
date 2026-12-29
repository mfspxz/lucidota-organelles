//! Reference organelle: epistemic-gate (codon `eg`).
//!
//! pt-oracle's verification gate, harvested BY COPY from
//! `~/workspace/full-send/projects/pt-oracle/app/src/gate.rs`
//! (kept as `gate.rs`; the single adaptation is the valence import:
//! the gate now takes `TernaryValence` from `ref-ontology-terms` —
//! the harvested go-ontology — instead of the `go-ontology` path
//! dependency, which is exactly the convergence the source itself
//! documents).
//!
//! The gate promotes Candidate→Proven through receipt-based rule
//! evaluation:
//!
//! - [`VerificationGate`] is the seam: `verify` (evaluate a claim
//!   against evidence receipts, emit an [`OracleReceipt`]),
//!   `promote` (quorum of Proven receipts for an artifact hash),
//!   `demote` (a non-empty refutation taints).
//! - [`RuleEngine`] is the validator seam: rules are caller-supplied
//!   closures `Fn(&[u8], &[OracleReceipt]) -> VerificationResult`;
//!   the verdict ratio maps ≥0.67 → Proven, ≤0.33 → Tainted, else
//!   Candidate. No rules registered → Candidate, never Proven.
//! - [`Oracle`] is the reference gate: a `RuleEngine` pre-loaded
//!   with the `non_empty` rule, keeping every receipt it issues.
//!
//! The byte-span `Validator` in pt-oracle's `validator.rs` is NOT
//! part of this harvest: it is bound to pt-oracle's candidate store
//! and `pt-core` CAS types, so it does not extract cleanly as a
//! standalone piece (see APPLICATION.md). Callers plug span checks
//! in as `RuleEngine` rules — that is the seam the gate exposes.
//!
//! Everything below the re-exports is organelle glue (manifest +
//! trait surface), written for this crate; it is not harvested code.

mod gate;
pub mod shield;

pub use gate::{
    receipt_signing_payload, rule_non_empty, verify_receipt_signature, Oracle, OracleError,
    OracleReceipt, RuleEngine, Valence, VerificationGate, VerificationResult,
};
pub use shield::{
    commit_payload, lint_building_manifest, lint_building_manifest_json, mint_with_key, receipt_id,
    shield_signing_payload, verify_chain, verify_shield, Building, BuildingManifest, MintRequest,
    PolicyDecision, ProofRef, ShieldError, ShieldReceipt, ShieldStatus, TrustedSigner,
    BUILDING_MANIFEST_SCHEMA, SHIELD_ALG, SHIELD_SCHEMA,
};

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use super::{Oracle, VerificationGate};
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde_json::Value;
    use std::sync::{Arc, Mutex};

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            index: 0,
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "epistemic-gate".to_string(),
            codon: "eg".to_string(),
            version: "1.0.0".to_string(),
            description: "receipt-based Candidate→Proven verification gate (pt-oracle harvest)"
                .to_string(),
            contracts: vec![
                Contract {
                    op: "verify".to_string(),
                    description: "evaluate a claim (hex artifact hash, agent, claim text) and return the gate receipt".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object",
                        "required": ["artifact_hash_hex", "agent", "claim"],
                        "properties": {
                            "artifact_hash_hex": {"type": "string"},
                            "agent": {"type": "string"},
                            "claim": {"type": "string"}
                        }
                    }),
                    mutation_class: None,
                    required_capability: None,
                },
                Contract {
                    op: "shield_mint".to_string(),
                    description: "mint a cutecity shield receipt under the gate identity; PROVEN refused at surface (quorum promotion owns PROVEN), capability shield.mint required".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object",
                        "required": ["epoch", "request"],
                        "properties": {
                            "epoch": {"type": "integer", "minimum": 0},
                            "request": {"type": "object"}
                        }
                    }),
                    mutation_class: None,
                    required_capability: Some("shield.mint".to_string()),
                },
                Contract {
                    op: "shield_verify".to_string(),
                    description: "verify a shield receipt against a pinned trust root supplied by the caller; verdict is output, not error".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object",
                        "required": ["receipt", "trusted_pubkey_hex", "epoch", "valid_from", "valid_until", "now"],
                        "properties": {
                            "receipt": {"type": "object"},
                            "trusted_pubkey_hex": {"type": "string"},
                            "epoch": {"type": "integer", "minimum": 0},
                            "valid_from": {"type": "integer", "minimum": 0},
                            "valid_until": {"type": "integer", "minimum": 0},
                            "revoked": {"type": "boolean"},
                            "now": {"type": "integer", "minimum": 0}
                        }
                    }),
                    mutation_class: None,
                    required_capability: None,
                },
                Contract {
                    op: "promote".to_string(),
                    description: "quorum check over Proven receipts for an artifact hash".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object",
                        "required": ["artifact_hash_hex", "receipts", "quorum"],
                        "properties": {
                            "artifact_hash_hex": {"type": "string"},
                            "receipts": {"type": "array"},
                            "quorum": {"type": "integer", "minimum": 1}
                        }
                    }),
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

    pub struct EpistemicGate {
        manifest: OrganelleManifest,
        // One Oracle (one signing identity) for the life of the
        // organelle instance: receipts issued by `verify` must verify
        // under the same key `promote` checks. A fresh Oracle per call
        // silently rotated the key and broke continuity (fixed
        // 2026-12-23, OPERATION AUTOCATALYSIS). Restart continuity
        // requires a persisted signing key supplied by the host;
        // until that seam exists, receipts also carry the gate
        // public key so third parties can verify them standalone.
        oracle: Mutex<Oracle>,
    }

    pub fn organelle() -> Arc<dyn Organelle> {
        Arc::new(EpistemicGate {
            manifest: manifest(),
            oracle: Mutex::new(Oracle::new()),
        })
    }

    fn hash32(hex_str: &str) -> Result<[u8; 32], OrganelleError> {
        // Length checked before slicing: odd-length or non-ASCII
        // input must error, never panic (shield audit 2026-12-23).
        if hex_str.len() != 64 || !hex_str.is_ascii() {
            return Err(OrganelleError::failed(
                "artifact_hash_hex must be 64 hex chars",
            ));
        }
        let bytes = (0..hex_str.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex_str[i..i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|_| OrganelleError::failed("bad artifact_hash_hex"))?;
        bytes
            .try_into()
            .map_err(|_| OrganelleError::failed("artifact_hash_hex must be 32 bytes"))
    }

    impl Organelle for EpistemicGate {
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
            let mut oracle = self
                .oracle
                .lock()
                .map_err(|_| OrganelleError::failed("epistemic gate lock poisoned"))?;
            match op {
                "verify" => {
                    let hash = hash32(input["artifact_hash_hex"].as_str().unwrap_or(""))?;
                    let agent = input["agent"].as_str().unwrap_or("");
                    let claim = input["claim"].as_str().unwrap_or("");
                    let receipt = oracle
                        .verify(&hash, agent, claim.as_bytes(), &[])
                        .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    // Full signed receipt + gate public key: dropping
                    // the signature here made promotion impossible
                    // through the organelle surface.
                    Ok(serde_json::json!({
                        "verdict": receipt.verdict.as_int(),
                        "absurd_tag": receipt.absurd_tag,
                        "findings": receipt.findings,
                        "receipt": serde_json::to_value(&receipt)
                            .map_err(|e| OrganelleError::failed(e.to_string()))?,
                        "gate_public_key": oracle.public_key().to_vec(),
                    }))
                }
                "shield_mint" => {
                    let epoch = input["epoch"].as_u64().unwrap_or(0);
                    let req: super::MintRequest = serde_json::from_value(input["request"].clone())
                        .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    if req.status == super::ShieldStatus::Proven {
                        return Err(OrganelleError::failed(
                            "PROVEN not mintable via surface; quorum promotion owns PROVEN",
                        ));
                    }
                    let receipt = oracle
                        .mint_shield(epoch, req)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    Ok(serde_json::json!({
                        "receipt": serde_json::to_value(&receipt)
                            .map_err(|e| OrganelleError::failed(e.to_string()))?,
                        "receipt_id": super::receipt_id(&receipt),
                        "gate_public_key": oracle.public_key().to_vec(),
                    }))
                }
                "shield_verify" => {
                    let receipt: super::ShieldReceipt =
                        serde_json::from_value(input["receipt"].clone())
                            .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    let pubkey = hash32(input["trusted_pubkey_hex"].as_str().unwrap_or(""))?;
                    let trust = super::TrustedSigner {
                        pubkey,
                        epoch: input["epoch"].as_u64().unwrap_or(0),
                        valid_from: input["valid_from"].as_u64().unwrap_or(0),
                        valid_until: input["valid_until"].as_u64().unwrap_or(0),
                        revoked: input["revoked"].as_bool().unwrap_or(false),
                    };
                    let now = input["now"].as_u64().unwrap_or(0);
                    match super::verify_shield(&receipt, &trust, now) {
                        Ok(()) => Ok(serde_json::json!({"valid": true})),
                        Err(e) => Ok(serde_json::json!({
                            "valid": false,
                            "reason": e.to_string(),
                        })),
                    }
                }
                "promote" => {
                    let hash = hash32(input["artifact_hash_hex"].as_str().unwrap_or(""))?;
                    let receipts: Vec<super::OracleReceipt> =
                        serde_json::from_value(input["receipts"].clone())
                            .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    let quorum = input["quorum"].as_u64().unwrap_or(0) as usize;
                    let valence = oracle
                        .promote(&hash, &receipts, quorum)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    Ok(serde_json::json!({"valence": valence.as_int()}))
                }
                _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
