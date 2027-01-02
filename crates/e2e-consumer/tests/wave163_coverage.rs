use e2e_consumer::chain::{run_chain, ChainOptions};
use e2e_consumer::*;
use organelle_host::{CallVerdict, Receipt, ReceiptAnchor, ReceiptKind};
use organelle_manifest::{Transport, Valence};
use serde_json::json;
use std::path::PathBuf;

fn anchor() -> ReceiptAnchor {
    ReceiptAnchor {
        format: 1,
        seq: 3,
        head_id: "a".repeat(64),
        count: 3,
        ts: "2026-12-24T00:00:00Z".into(),
    }
}
fn receipt(seq: u64, prev: &str) -> Receipt {
    let mut r = Receipt {
        id: String::new(),
        ts: "2026-12-24T00:00:00Z".into(),
        seq,
        kind: ReceiptKind::Invocation,
        codon: "la".into(),
        op: "append".into(),
        manifest_version: "1.0.0".into(),
        caller: "alice".into(),
        granted_capabilities: vec!["ledger.write".into()],
        transport: Some(Transport::Rest),
        input_hash: "a".repeat(64),
        output_hash: "b".repeat(64),
        verdict: CallVerdict::Ok,
        valence: Valence::Candidate,
        typed_outcome: None,
        prev: prev.into(),
        note: None,
    };
    r.id = r.compute_id();
    r
}
fn write_orl1(name: &str, receipts: &[Receipt]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("e2e-wave163-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("receipts.orl1");
    let mut bytes = Vec::new();
    for r in receipts {
        let body = serde_json::to_vec(r).unwrap();
        bytes.extend_from_slice(b"ORL1");
        bytes.extend_from_slice(&(body.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&body);
    }
    std::fs::write(&path, bytes).unwrap();
    path
}
fn manifests() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("e2e-wave163-manifests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("manifests.json");
    std::fs::write(
        &path,
        json!({"organelles": [
            {"codon": "tt", "transports": ["rest"],
             "authority": {"required_capability": null},
             "contracts": [{"op": "transform", "required_capability": null}]}
        ]})
        .to_string(),
    )
    .unwrap();
    (dir, path)
}
fn opts(manifests: PathBuf) -> ChainOptions {
    ChainOptions {
        base: Some("http://127.0.0.1:1".into()),
        socket: None,
        manifests: Some(manifests),
        receipt_log: None,
        caller: "test".into(),
        ttl_secs: 60,
    }
}

#[test]
fn valid_anchor_and_chain_preserved_wave163() {
    let key = [9u8; 32];
    let signed = sign_anchor(anchor(), key, Some("op-1".into()));
    assert!(verify_signed_anchor(&signed, key).is_ok());
    let r1 = receipt(1, "GENESIS");
    let r2 = receipt(2, &r1.id);
    let path = write_orl1("valid", &[r1, r2]);
    assert_eq!(load_verified_chain(&path).unwrap().len(), 2);
    assert!(argv_carries_grant(&["--grant=x".into()]));
}

#[test]
fn grant_header_injection_and_identity_validation() {
    // CRLF in the bearer grant is HTTP header injection; it must be
    // refused before any connection is attempted.
    let e = call_raw(
        "http://127.0.0.1:1",
        Some("tok\r\nX-Injected: 1"),
        "alice",
        "la",
        "append",
        json!({}),
    )
    .unwrap_err();
    assert!(e.contains("grant"), "injection not named: {e}");
    for (caller, codon, op) in [
        (" alice", "la", "append"),
        ("alice\u{e0100}", "la", "append"),
        ("alice", "", "append"),
        ("alice", "la", "append op"),
    ] {
        let e = call_raw("http://127.0.0.1:1", None, caller, codon, op, json!({})).unwrap_err();
        assert!(
            !e.contains("connect"),
            "identity {caller:?}/{codon:?}/{op:?} reached connect: {e}"
        );
    }
    // Port 0 and path-carrying bases are malformed, not loopback.
    for base in [
        "http://127.0.0.1:0",
        "http://127.0.0.1:8080/path",
        "http://user@127.0.0.1:8080",
    ] {
        let e = call_raw(base, None, "alice", "la", "append", json!({})).unwrap_err();
        assert!(!e.contains("connect"), "base {base:?} reached connect: {e}");
    }
}

#[test]
fn anchor_fields_validated_against_injection() {
    let key = [9u8; 32];
    // Newline-bearing fields make the canonical encoding ambiguous.
    let mut bad = anchor();
    bad.head_id = format!("{}\ncount=999", "a".repeat(64));
    assert!(verify_signed_anchor(&sign_anchor(bad, key, None), key).is_err());
    let mut bad = anchor();
    bad.format = 2;
    assert!(verify_signed_anchor(&sign_anchor(bad, key, None), key).is_err());
    let mut bad = anchor();
    bad.count = 99; // count > seq is inconsistent
    assert!(verify_signed_anchor(&sign_anchor(bad, key, None), key).is_err());
    let mut bad = anchor();
    bad.ts = "2026-12-24\nseq=999".into();
    assert!(verify_signed_anchor(&sign_anchor(bad, key, None), key).is_err());
    // Uppercase / padded MAC and invisible key_id refused.
    let mut signed = sign_anchor(anchor(), key, Some("op\u{e0100}".into()));
    assert!(verify_signed_anchor(&signed, key).is_err());
    signed = sign_anchor(anchor(), key, None);
    signed.mac = signed.mac.to_uppercase();
    assert!(verify_signed_anchor(&signed, key).is_err());
    // check_anchor applies the same field validation unsigned.
    let mut bad = anchor();
    bad.format = 0;
    assert!(check_anchor(&[], &bad).is_err());
}

#[test]
fn chain_must_start_at_seq_one_and_be_nonempty() {
    let empty = write_orl1("empty", &[]);
    assert!(load_verified_chain(&empty).is_err(), "empty chain verified");
    let r = receipt(999, "GENESIS");
    let path = write_orl1("seq999", &[r]);
    assert!(
        load_verified_chain(&path).is_err(),
        "seq-999 genesis verified"
    );
    let r = receipt(0, "GENESIS");
    let path = write_orl1("seq0", &[r]);
    assert!(
        load_verified_chain(&path).is_err(),
        "seq-0 genesis verified"
    );
}

#[test]
fn chain_preflight_strict_shapes() {
    let (_d, m) = manifests();
    // Mistyped expect was silently ignored (no assertion checked).
    let spec = json!({"name": "x", "transport": "rest", "steps": [
        {"codon": "tt", "op": "transform", "input": {}, "expect": "result==x"}]});
    let rec = run_chain(&spec, [7u8; 32], &opts(m.clone()));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
    // Unknown spec/step fields refused.
    let spec = json!({"name": "x", "transport": "rest", "bogus": 1, "steps": [
        {"codon": "tt", "op": "transform", "input": {}}]});
    let rec = run_chain(&spec, [7u8; 32], &opts(m.clone()));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
    let spec = json!({"name": "x", "transport": "rest", "steps": [
        {"codon": "tt", "op": "transform", "input": {}, "bogus": 1}]});
    let rec = run_chain(&spec, [7u8; 32], &opts(m.clone()));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
    // Duplicate / blank caps refused (least-privilege set is exact).
    let spec = json!({"name": "x", "transport": "rest", "caps": ["", ""], "steps": [
        {"codon": "tt", "op": "transform", "input": {}}]});
    let rec = run_chain(&spec, [7u8; 32], &opts(m));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
}

#[test]
fn chain_manifest_capability_shape_strict() {
    // required_capability mistyped (number) was dropped to None,
    // minting a capless grant for a capped op.
    let dir = std::env::temp_dir().join(format!("e2e-wave163-badcap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("manifests.json");
    std::fs::write(
        &path,
        json!({"organelles": [
            {"codon": "tt", "transports": ["rest"],
             "authority": {"required_capability": null},
             "contracts": [{"op": "transform", "required_capability": 7}]}
        ]})
        .to_string(),
    )
    .unwrap();
    let spec = json!({"name": "x", "transport": "rest", "steps": [
        {"codon": "tt", "op": "transform", "input": {}}]});
    let rec = run_chain(&spec, [7u8; 32], &opts(path));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
    // Duplicate codon manifests: first-wins silently.
    let path2 = dir.join("manifests2.json");
    std::fs::write(
        &path2,
        json!({"organelles": [
            {"codon": "tt", "transports": ["rest"],
             "authority": {"required_capability": null},
             "contracts": [{"op": "transform", "required_capability": null}]},
            {"codon": "tt", "transports": ["rest"],
             "authority": {"required_capability": null},
             "contracts": [{"op": "transform", "required_capability": "tt.write"}]}
        ]})
        .to_string(),
    )
    .unwrap();
    let rec = run_chain(&spec, [7u8; 32], &opts(path2));
    assert_eq!(rec["verdict"], json!("preflight_failed"), "{rec}");
}
