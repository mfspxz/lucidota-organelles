// Wave128: ref-epistemic-gate 23 -> 29. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::MutationClass;
use ref_epistemic_gate::{
    mint_with_key, organelle, verify_chain, verify_shield, MintRequest, Oracle, PolicyDecision,
    ProofRef, RuleEngine, ShieldStatus, TrustedSigner, Valence, VerificationGate,
    VerificationResult,
};
use serde_json::json;
use std::sync::Arc;

struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _caller: &str,
        _trace: &str,
        _codon: &str,
        _op: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        Err(OrganelleError::failed("dummy host"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
}

fn call(
    org: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, OrganelleError> {
    let ctx = CallContext::new("test", vec!["shield.mint".to_string()]);
    org.handle(&ctx, &DummyHost, op, input)
}

fn shield_req() -> MintRequest {
    MintRequest {
        building_id: "lucidota-gate".to_string(),
        prev_hash_hex: "0".repeat(64),
        seq: 0,
        status: ShieldStatus::Unknown,
        policy: PolicyDecision::Deny,
        payload_commitment_hex: "a".repeat(64),
        jurisdiction: "CA-BC".to_string(),
        repo_head: "b".repeat(40),
        issued_at: 1_800_000_000,
        expires_at: 1_900_000_000,
        nonce_hex: "c".repeat(32),
        proof: None,
    }
}

#[test]
fn guard_valid_semantics_preserved() {
    let mut o = Oracle::new();
    let receipts: Vec<_> = ["agent-a", "agent-b"]
        .iter()
        .map(|a| o.verify(&[9; 32], a, b"claim", &[]).unwrap())
        .collect();
    assert!(receipts.iter().all(|r| r.verdict == Valence::Proven));
    assert_eq!(o.promote(&[9; 32], &receipts, 2).unwrap(), Valence::Proven);
    assert_eq!(
        o.promote(&[9; 32], &receipts, 3).unwrap(),
        Valence::Candidate
    );
    // Empty claim stays Tainted (pinned), empty refutation refused.
    assert_eq!(
        o.verify(&[9; 32], "agent-a", b"", &[]).unwrap().verdict,
        Valence::Tainted
    );
    assert!(o.demote(&[9; 32], b"").is_err());
}

#[test]
fn organelle_missing_mistyped_unknown_and_schemas_strict() {
    // unwrap_or defaults conflated missing/mistyped: a mistyped
    // `revoked: "true"` read as false, mistyped epoch/now as 0,
    // mistyped claim as "" (Tainted instead of rejected).
    let org = organelle();
    let hash = "ab".repeat(32);
    let missing = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a"}),
    )
    .unwrap_err();
    let mistyped = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a", "claim": 42}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    // Unknown fields were silently ignored on every op.
    assert!(call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a", "claim": "x", "note": 1})
    )
    .is_err());
    assert!(call(
        &org,
        "promote",
        json!({"artifact_hash_hex": hash, "receipts": [], "quorum": "1"})
    )
    .is_err());
    assert!(call(
        &org,
        "promote",
        json!({"artifact_hash_hex": hash, "receipts": [], "quorum": 1.5})
    )
    .is_err());
    // Mint a shield receipt, then verify with mistyped trust fields.
    let minted = call(
        &org,
        "shield_mint",
        json!({"epoch": 1, "request": serde_json::to_value(shield_req()).unwrap()}),
    )
    .unwrap();
    let receipt = minted["receipt"].clone();
    let pubkey_hex = receipt["signer_pubkey_hex"].as_str().unwrap().to_string();
    let base = json!({
        "receipt": receipt, "trusted_pubkey_hex": pubkey_hex, "epoch": 1,
        "valid_from": 0, "valid_until": 4_000_000_000u64, "now": 1_800_000_100u64
    });
    assert_eq!(
        call(&org, "shield_verify", base.clone()).unwrap()["valid"],
        json!(true)
    );
    for (field, value) in [
        ("revoked", json!("true")),
        ("epoch", json!("1")),
        ("now", json!("1800000100")),
        ("valid_until", json!(null)),
    ] {
        let mut input = base.clone();
        input[field] = value;
        assert!(
            call(&org, "shield_verify", input).is_err(),
            "mistyped {field} defaulted instead of rejected"
        );
    }
    // Schemas closed and mutation classes declared.
    let m = org.manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{} schema open",
            c.op
        );
        assert!(c.mutation_class.is_some(), "{} mutation undeclared", c.op);
    }
    let verify = m.contracts.iter().find(|c| c.op == "verify").unwrap();
    assert_eq!(verify.mutation_class, Some(MutationClass::ReadOnly));
}

#[test]
fn agent_identities_canonical_for_witness_counting() {
    // "a", "a " and "a<variation-selector>" counted as three
    // distinct quorum witnesses; empty agents minted receipts.
    let mut o = Oracle::new();
    for agent in ["", " a", "a ", "a\u{fe0f}", "a\u{3164}", "a\u{202e}"] {
        assert!(
            o.verify(&[9; 32], agent, b"claim", &[]).is_err(),
            "agent {agent:?} accepted"
        );
    }
    assert!(o.verify(&[9; 32], &"a".repeat(129), b"claim", &[]).is_err());
    // Oversize claims are refused, not signed into receipts.
    assert!(o
        .verify(&[9; 32], "agent-a", &vec![b'x'; 1_000_001], &[])
        .is_err());
}

#[test]
fn rule_engine_duplicate_order_and_confidence() {
    // Re-registering a rule silently replaced it; evaluation
    // order was HashMap order; NaN confidence flowed into
    // findings verbatim.
    let mut engine = RuleEngine::new();
    engine.register("b-rule", |_, _| VerificationResult {
        rule_name: "b-rule".into(),
        passed: true,
        confidence: f32::NAN,
        detail: "b".into(),
    });
    engine.register("a-rule", |_, _| VerificationResult {
        rule_name: "a-rule".into(),
        passed: true,
        confidence: 2.5,
        detail: "a".into(),
    });
    engine.register("a-rule", |_, _| VerificationResult {
        rule_name: "a-rule".into(),
        passed: false,
        confidence: 1.0,
        detail: "replacement".into(),
    });
    let (verdict, results) = engine.evaluate(b"claim", &[]);
    assert_eq!(
        verdict,
        Valence::Proven,
        "duplicate rule replaced the first"
    );
    let names: Vec<&str> = results.iter().map(|r| r.rule_name.as_str()).collect();
    assert_eq!(
        names,
        ["a-rule", "b-rule"],
        "evaluation order not deterministic"
    );
    assert!(
        results
            .iter()
            .all(|r| r.confidence.is_finite() && (0.0..=1.0).contains(&r.confidence)),
        "confidence not normalized: {:?}",
        results.iter().map(|r| r.confidence).collect::<Vec<_>>()
    );
}

#[test]
fn shield_field_shapes_and_chain_seq_overflow() {
    // A signing key is needed only as bytes; use the oracle's
    // mint path through mint_with_key via a receipt round-trip
    // is unavailable here, so exercise validation through the
    // organelle surface for shape defects and verify_shield for
    // signature malleation.
    let org = organelle();
    for (tag, mutate) in [
        ("jurisdiction dashes", "jurisdiction"),
        ("slug double dash", "building_id"),
        ("proof on disproven", "proof"),
    ] {
        let mut req = shield_req();
        match mutate {
            "jurisdiction" => req.jurisdiction = "--".to_string(),
            "building_id" => req.building_id = "a--b".to_string(),
            _ => {
                req.status = ShieldStatus::Disproven;
                req.proof = Some(ProofRef {
                    verifier_exit_code: 0,
                    evidence_digest_hex: "d".repeat(64),
                });
            }
        }
        let out = call(
            &org,
            "shield_mint",
            json!({"epoch": 1, "request": serde_json::to_value(&req).unwrap()}),
        );
        assert!(out.is_err(), "{tag} minted: {out:?}");
    }
    // Uppercase signature hex is a malleated receipt encoding.
    let minted = call(
        &org,
        "shield_mint",
        json!({"epoch": 1, "request": serde_json::to_value(shield_req()).unwrap()}),
    )
    .unwrap();
    let mut receipt: ref_epistemic_gate::ShieldReceipt =
        serde_json::from_value(minted["receipt"].clone()).unwrap();
    let trust = TrustedSigner {
        pubkey: {
            let bytes = (0..32)
                .map(|i| {
                    u8::from_str_radix(&receipt.signer_pubkey_hex[i * 2..i * 2 + 2], 16).unwrap()
                })
                .collect::<Vec<_>>();
            bytes.try_into().unwrap()
        },
        epoch: 1,
        valid_from: 0,
        valid_until: 4_000_000_000,
        revoked: false,
    };
    verify_shield(&receipt, &trust, 1_800_000_100).unwrap();
    receipt.signature_hex = receipt.signature_hex.to_uppercase();
    assert!(
        verify_shield(&receipt, &trust, 1_800_000_100).is_err(),
        "uppercase signature hex verified"
    );
    // Chain seq arithmetic must not overflow-panic at u64::MAX.
    let mut genesis = shield_req();
    genesis.seq = u64::MAX;
    genesis.prev_hash_hex = "f".repeat(64);
    let minted_max = call(
        &org,
        "shield_mint",
        json!({"epoch": 1, "request": serde_json::to_value(&genesis).unwrap()}),
    )
    .unwrap();
    let r_max: ref_epistemic_gate::ShieldReceipt =
        serde_json::from_value(minted_max["receipt"].clone()).unwrap();
    let r0: ref_epistemic_gate::ShieldReceipt =
        serde_json::from_value(minted["receipt"].clone()).unwrap();
    assert!(verify_chain(&[r_max, r0], &trust, 1_800_000_100).is_err());
    let _ = mint_with_key; // (surface mint exercised above)
}

#[test]
fn demote_taints_promotion() {
    // demote() was stateless: a refuted artifact still promoted
    // on the same receipts immediately afterwards.
    let mut o = Oracle::new();
    let receipts: Vec<_> = ["agent-a", "agent-b"]
        .iter()
        .map(|a| o.verify(&[9; 32], a, b"claim", &[]).unwrap())
        .collect();
    assert_eq!(o.promote(&[9; 32], &receipts, 2).unwrap(), Valence::Proven);
    assert_eq!(o.demote(&[9; 32], b"refutation").unwrap(), Valence::Tainted);
    assert_eq!(
        o.promote(&[9; 32], &receipts, 2).unwrap(),
        Valence::Tainted,
        "demoted artifact still promotes"
    );
    // A different artifact is unaffected.
    let other: Vec<_> = ["agent-a", "agent-b"]
        .iter()
        .map(|a| o.verify(&[7; 32], a, b"claim", &[]).unwrap())
        .collect();
    assert_eq!(o.promote(&[7; 32], &other, 2).unwrap(), Valence::Proven);
}
