//! Reference organelle: evidence-gate (codon `ev`).
//!
//! The anti-overclaim evidence gate, harvested BY COPY from
//! pt-forged (`~/workspace/full-send/projects/pt-crypto-infra/
//! app/pt-forged/src/`): `lib.rs` (9 lines, kept byte-identical as
//! `forged.rs`) and `evidence_gate.rs` (originally byte-identical
//! under `forged/evidence_gate.rs`; wave123 hardened its claim
//! classifier against evasion spellings). The project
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

/// Wave158: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank) — identities, echoes, and claim normalization.
pub(crate) fn invisible_ext(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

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
            let mut echo: String = rest
                .chars()
                .take(64)
                .map(|c| {
                    if c.is_control() || invisible_ext(c) {
                        '?'
                    } else {
                        c
                    }
                })
                .collect();
            if rest.chars().count() > 64 {
                echo.push('\u{2026}');
            }
            *b = format!("unrecognized_status:{echo}");
        }
    }
    if claim_text.len() > 100_000 {
        v.blockers.push("claim_too_large".into());
    }
    if status.len() > 256 {
        v.blockers.push("status_too_large".into());
    }
    // Wave123: bound admission is stricter than the forged lint —
    // empty/neutral claims name no checkable surface, and
    // Partial/Upgrade statuses are not a pass. Padded status is
    // non-canonical (classify_status trims for the lint only).
    if claim_text
        .chars()
        .all(|c| c.is_whitespace() || c.is_control() || invisible_ext(c))
    {
        v.blockers.push("empty_claim".into());
    } else if v.claim_class == ClaimClass::Neutral {
        v.blockers.push("unscoped_claim".into());
    }
    if claim_text.chars().any(|c| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{061c}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
    }) {
        v.blockers.push("claim_contains_bidi_or_control".into());
    }
    if status.trim() != status {
        v.blockers.push("noncanonical_status".into());
    }
    match v.status_class {
        StatusClass::Partial => v.blockers.push("status_partial".into()),
        StatusClass::Upgrade => v.blockers.push("status_not_terminal_pass".into()),
        _ => {}
    }
    for (name, value) in [
        ("claim_id", claim_id),
        ("scope", scope),
        ("schema_revision", schema_revision),
    ] {
        if value.trim().is_empty() {
            v.blockers.push(format!("missing_{name}"));
        } else if value.trim() != value
            || value.chars().count() > 4096
            || value.chars().any(|c| c.is_control() || invisible_ext(c))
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
            description: "anti-overclaim claim/status evidence gate producing GateVerdicts (pt-forged harvest); strict fields (missing/null/mistyped named), extended-invisible claim evasion normalized, echoes masked".to_string(),
            contracts: vec![Contract {
                op: "gate".to_string(),
                description: "admit or block a bound (claim, status, claim_id, scope, schema_revision) tuple, with named blockers; absent schema_recognized fails closed".to_string(),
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
                mutation_class: Some(MutationClass::ReadOnly),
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
                    let obj = input.as_object().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!(
                                "gate input must be an object, got {}",
                                match &input {
                                    Value::Null => "null",
                                    Value::Bool(_) => "boolean",
                                    Value::Number(_) => "number",
                                    Value::String(_) => "string",
                                    Value::Array(_) => "array",
                                    Value::Object(_) => "object",
                                }
                            ),
                        )
                    })?;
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
                            let mut echo: String = k
                                .chars()
                                .take(64)
                                .map(|c| {
                                    if c.is_control() || super::invisible_ext(c) {
                                        '?'
                                    } else {
                                        c
                                    }
                                })
                                .collect();
                            if k.chars().count() > 64 {
                                echo.push('\u{2026}');
                            }
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("unknown field \"{echo}\" for op gate"),
                            ));
                        }
                    }
                    // Wave158: missing/null/mistyped distinct.
                    let s = |k: &str| -> Result<String, OrganelleError> {
                        match input.get(k) {
                            None => Err(OrganelleError::new(
                                "rejected",
                                format!("missing field \"{k}\""),
                            )),
                            Some(Value::Null) => Err(OrganelleError::new(
                                "rejected",
                                format!("field \"{k}\" must be a string, got null"),
                            )),
                            Some(v) => v.as_str().map(|x| x.to_string()).ok_or_else(|| {
                                OrganelleError::new(
                                    "rejected",
                                    format!(
                                        "field \"{k}\" must be a string, got {}",
                                        match v {
                                            Value::Bool(_) => "boolean",
                                            Value::Number(_) => "number",
                                            Value::Array(_) => "array",
                                            Value::Object(_) => "object",
                                            _ => "string",
                                        }
                                    ),
                                )
                            }),
                        }
                    };
                    let schema_recognized = match input.get("schema_recognized") {
                        None => false,
                        Some(Value::Null) => {
                            return Err(OrganelleError::new(
                                "rejected",
                                "field \"schema_recognized\" must be a boolean, got null",
                            ))
                        }
                        Some(v) => v.as_bool().ok_or_else(|| {
                            OrganelleError::new(
                                "rejected",
                                format!(
                                    "field \"schema_recognized\" must be a boolean, got {}",
                                    match v {
                                        Value::Number(_) => "number",
                                        Value::String(_) => "string",
                                        Value::Array(_) => "array",
                                        Value::Object(_) => "object",
                                        _ => "boolean",
                                    }
                                ),
                            )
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
                _ => Err(OrganelleError::not_found(format!("unknown op {}", {
                    let mut echo: String = op
                        .chars()
                        .take(64)
                        .map(|c| {
                            if c.is_control() || super::invisible_ext(c) {
                                '?'
                            } else {
                                c
                            }
                        })
                        .collect();
                    if op.chars().count() > 64 {
                        echo.push('\u{2026}');
                    }
                    echo
                }))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
