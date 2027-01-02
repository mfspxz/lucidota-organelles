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
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "epistemic-gate".to_string(),
            codon: "eg".to_string(),
            version: "1.0.0".to_string(),
            description: "receipt-based Candidate→Proven verification gate (pt-oracle harvest); strict field handling: missing/null/mistyped distinct, unknown fields rejected"
                .to_string(),
            contracts: vec![
                Contract {
                    op: "verify".to_string(),
                    description: "evaluate a claim (hex artifact hash, agent, claim text) and return the gate receipt".to_string(),
                    // Wave128: schemas were open/unbounded and
                    // mutation classes undeclared.
                    input_schema: serde_json::json!({
                        "type": "object", "additionalProperties": false,
                        "required": ["artifact_hash_hex", "agent", "claim"],
                        "properties": {
                            "artifact_hash_hex": {"type": "string", "pattern": "^[0-9a-f]{64}$"},
                            "agent": {"type": "string", "minLength": 1, "maxLength": 128},
                            "claim": {"type": "string", "maxLength": 1000000}
                        }
                    }),
                    mutation_class: Some(MutationClass::ReadOnly),
                    required_capability: None,
                },
                Contract {
                    op: "shield_mint".to_string(),
                    description: "mint a cutecity shield receipt under the gate identity; PROVEN refused at surface (quorum promotion owns PROVEN), capability shield.mint required".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object", "additionalProperties": false,
                        "required": ["epoch", "request"],
                        "properties": {
                            "epoch": {"type": "integer", "minimum": 0},
                            "request": {"type": "object"}
                        }
                    }),
                    mutation_class: Some(MutationClass::Write),
                    required_capability: Some("shield.mint".to_string()),
                },
                Contract {
                    op: "shield_verify".to_string(),
                    description: "verify a shield receipt against a pinned trust root supplied by the caller; verdict is output, not error".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object", "additionalProperties": false,
                        "required": ["receipt", "trusted_pubkey_hex", "epoch", "valid_from", "valid_until", "now"],
                        "properties": {
                            "receipt": {"type": "object"},
                            "trusted_pubkey_hex": {"type": "string", "pattern": "^[0-9a-f]{64}$"},
                            "epoch": {"type": "integer", "minimum": 0},
                            "valid_from": {"type": "integer", "minimum": 0},
                            "valid_until": {"type": "integer", "minimum": 0},
                            "revoked": {"type": "boolean"},
                            "now": {"type": "integer", "minimum": 0}
                        }
                    }),
                    mutation_class: Some(MutationClass::ReadOnly),
                    required_capability: None,
                },
                Contract {
                    op: "promote".to_string(),
                    description: "quorum check over Proven receipts for an artifact hash".to_string(),
                    input_schema: serde_json::json!({
                        "type": "object", "additionalProperties": false,
                        "required": ["artifact_hash_hex", "receipts", "quorum"],
                        "properties": {
                            "artifact_hash_hex": {"type": "string", "pattern": "^[0-9a-f]{64}$"},
                            "receipts": {"type": "array", "maxItems": 10000},
                            "quorum": {"type": "integer", "minimum": 1, "maximum": 10000}
                        }
                    }),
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
        // Wave128: uppercase hex was a malleated spelling.
        if hex_str.len() != 64
            || !hex_str
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(OrganelleError::failed(
                "artifact_hash_hex must be 64 lowercase hex chars",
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

    // Wave128: missing vs mistyped distinct on every field;
    // unwrap_or defaults turned mistyped `revoked` into false
    // and mistyped epoch/now/quorum into 0.
    fn bounded_echo(s: &str) -> String {
        let mut out: String = s
            .chars()
            .take(64)
            .map(|c| {
                if c.is_control()
                    || matches!(c,
                        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                        | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                        | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                        | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                {
                    '?'
                } else {
                    c
                }
            })
            .collect();
        if s.chars().count() > 64 {
            out.push('…');
        }
        out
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

    fn req_str<'a>(input: &'a Value, field: &str) -> Result<&'a str, OrganelleError> {
        match input.get(field) {
            None => Err(OrganelleError::failed(format!("missing field {field}"))),
            Some(v) => v.as_str().ok_or_else(|| {
                OrganelleError::failed(format!(
                    "mistyped field {field}: want string, got {}",
                    shape(v)
                ))
            }),
        }
    }

    fn req_u64(input: &Value, field: &str) -> Result<u64, OrganelleError> {
        match input.get(field) {
            None => Err(OrganelleError::failed(format!("missing field {field}"))),
            Some(v) => {
                if let Some(n) = v.as_u64() {
                    Ok(n)
                } else if v.is_f64() {
                    match v
                        .as_f64()
                        .filter(|f| f.fract() == 0.0 && *f >= 0.0 && *f < 9_007_199_254_740_992.0)
                    {
                        Some(f) => Ok(f as u64),
                        None => Err(OrganelleError::failed(format!(
                            "mistyped field {field}: want exact non-negative integer, got {}",
                            shape(v)
                        ))),
                    }
                } else {
                    Err(OrganelleError::failed(format!(
                        "mistyped field {field}: want non-negative integer, got {}",
                        shape(v)
                    )))
                }
            }
        }
    }

    fn req_field<'a>(input: &'a Value, field: &str) -> Result<&'a Value, OrganelleError> {
        input
            .get(field)
            .ok_or_else(|| OrganelleError::failed(format!("missing field {field}")))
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
            let allowed: &[&str] = match op {
                "verify" => &["artifact_hash_hex", "agent", "claim"],
                "shield_mint" => &["epoch", "request"],
                "shield_verify" => &[
                    "receipt",
                    "trusted_pubkey_hex",
                    "epoch",
                    "valid_from",
                    "valid_until",
                    "revoked",
                    "now",
                ],
                "promote" => &["artifact_hash_hex", "receipts", "quorum"],
                _ => {
                    return Err(OrganelleError::not_found(format!(
                        "unknown op {}",
                        bounded_echo(op)
                    )))
                }
            };
            let obj = input.as_object().ok_or_else(|| {
                OrganelleError::failed(format!("input must be object, got {}", shape(&input)))
            })?;
            if let Some((k, v)) = obj.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
                return Err(OrganelleError::failed(format!(
                    "unknown field {} ({})",
                    bounded_echo(k),
                    shape(v)
                )));
            }
            match op {
                "verify" => {
                    let hash = hash32(req_str(&input, "artifact_hash_hex")?)?;
                    let agent = req_str(&input, "agent")?;
                    let claim = req_str(&input, "claim")?;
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
                    let epoch = req_u64(&input, "epoch")?;
                    let req: super::MintRequest = serde_json::from_value(
                        req_field(&input, "request")?.clone(),
                    )
                    .map_err(|e| OrganelleError::failed(format!("mistyped field request: {e}")))?;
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
                    let receipt: super::ShieldReceipt = serde_json::from_value(
                        req_field(&input, "receipt")?.clone(),
                    )
                    .map_err(|e| OrganelleError::failed(format!("mistyped field receipt: {e}")))?;
                    let pubkey = hash32(req_str(&input, "trusted_pubkey_hex")?)?;
                    let revoked = match input.get("revoked") {
                        None => false,
                        Some(v) => v.as_bool().ok_or_else(|| {
                            OrganelleError::failed(format!(
                                "mistyped field revoked: want boolean, got {}",
                                shape(v)
                            ))
                        })?,
                    };
                    let trust = super::TrustedSigner {
                        pubkey,
                        epoch: req_u64(&input, "epoch")?,
                        valid_from: req_u64(&input, "valid_from")?,
                        valid_until: req_u64(&input, "valid_until")?,
                        revoked,
                    };
                    let now = req_u64(&input, "now")?;
                    match super::verify_shield(&receipt, &trust, now) {
                        Ok(()) => Ok(serde_json::json!({"valid": true})),
                        Err(e) => Ok(serde_json::json!({
                            "valid": false,
                            "reason": e.to_string(),
                        })),
                    }
                }
                "promote" => {
                    let hash = hash32(req_str(&input, "artifact_hash_hex")?)?;
                    let receipts_value = req_field(&input, "receipts")?;
                    if receipts_value.as_array().is_some_and(|a| a.len() > 10_000) {
                        return Err(OrganelleError::failed("receipts cap 10000"));
                    }
                    let receipts: Vec<super::OracleReceipt> =
                        serde_json::from_value(receipts_value.clone()).map_err(|e| {
                            OrganelleError::failed(format!("mistyped field receipts: {e}"))
                        })?;
                    let quorum = req_u64(&input, "quorum")?;
                    if quorum == 0 || quorum > 10_000 {
                        return Err(OrganelleError::failed("quorum must be 1..=10000"));
                    }
                    let valence = oracle
                        .promote(&hash, &receipts, quorum as usize)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?;
                    Ok(serde_json::json!({"valence": valence.as_int()}))
                }
                _ => unreachable!("op checked against allowlist above"),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
