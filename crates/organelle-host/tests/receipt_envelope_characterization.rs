//! Canon S5 characterization (plan: docs/CANON-S5-RECEIPT-ENVELOPE-PLAN.md).
//! Pins today's host Receipt serialized field set so a future envelope
//! wrapper is additive and any silent field drift fails loudly first.
use organelle_host::{CallVerdict, Receipt, ReceiptKind};

#[test]
fn s5_host_receipt_field_set_characterized() {
    let r = Receipt {
        id: "x".into(),
        ts: "2026-12-24T00:00:00Z".into(),
        seq: 1,
        kind: ReceiptKind::Invocation,
        codon: "c".into(),
        op: "op".into(),
        manifest_version: "1".into(),
        caller: "caller".into(),
        granted_capabilities: vec![],
        transport: None,
        input_hash: "00".into(),
        output_hash: "11".into(),
        verdict: CallVerdict::Ok,
        valence: organelle_manifest::Valence::Proven,
        chat: None,
        typed_outcome: None,
        prev: "GENESIS".into(),
        note: None,
    };
    let v = serde_json::to_value(&r).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "caller",
            "codon",
            "granted_capabilities",
            "id",
            "input_hash",
            "kind",
            "manifest_version",
            "note",
            "op",
            "output_hash",
            "prev",
            "seq",
            "transport",
            "ts",
            "typed_outcome",
            "valence",
            "verdict",
        ]
    );
    // No envelope fields exist yet: S5 must add, never rename in place.
    for absent in ["envelope_version", "receipt_type", "body_digest", "body"] {
        assert!(v.get(absent).is_none(), "{absent} appeared pre-S5");
    }
    // id is content-addressed over body: mutation moves compute_id.
    let mut m = r.clone();
    m.note = Some("tamper".into());
    assert_ne!(m.compute_id(), r.compute_id());
}
