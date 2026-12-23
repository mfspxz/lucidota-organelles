//! Regression: verify->promote continuity through the organelle surface.
//! Before 2026-12-23 the wrapper built a fresh Oracle per call (new
//! signing key each time) and dropped the signed receipt, so receipts
//! issued via `verify` could never promote via `promote`.
use organelle_host::{CallContext, Host};
use ref_epistemic_gate::organelle;

#[test]
fn verify_receipt_promotes_through_same_organelle() {
    let host = Host::new();
    host.register(organelle()).unwrap();
    let ctx = CallContext::new("autocatalysis-test", vec![]);
    let hash_hex = "09".repeat(32);
    let mut receipts = vec![];
    for agent in ["agent-a", "agent-b"] {
        let out = host
            .call(
                &ctx,
                "eg",
                "verify",
                serde_json::json!({
                    "artifact_hash_hex": hash_hex,
                    "agent": agent,
                    "claim": "a real claim"
                }),
            )
            .unwrap();
        let receipt = out.output["receipt"].clone();
        assert!(
            receipt["signature"].is_array(),
            "signed receipt must be returned: {out:?}"
        );
        assert!(out.output["gate_public_key"].is_array());
        receipts.push(receipt);
    }
    let out = host
        .call(
            &ctx,
            "eg",
            "promote",
            serde_json::json!({
                "artifact_hash_hex": hash_hex,
                "receipts": receipts,
                "quorum": 2
            }),
        )
        .unwrap();
    assert_eq!(
        out.output["valence"], 1,
        "two distinct signed witnesses promote"
    );
}
