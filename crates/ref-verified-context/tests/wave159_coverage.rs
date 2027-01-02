//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
#![allow(deprecated)]
use organelle_host::{CallContext, HostRef, OrganelleError};
use pt_forged::{gate, GateVerdict};
use pt_keystore::{KdfParams, KeyRole, Keystore};
use ref_verified_context::*;
use serde_json::{json, Value};
use std::path::PathBuf;
struct NoHost;
impl HostRef for NoHost {
    fn call_organelle(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("no host"))
    }
    fn approve_write_path(&self, _: &str) -> Result<PathBuf, OrganelleError> {
        Err(OrganelleError::failed("no host"))
    }
    fn approve_egress(&self, _: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::failed("no host"))
    }
}
fn ks() -> Keystore {
    Keystore::create_with_params(
        "wave159",
        KdfParams {
            m_cost_kib: 4096,
            t_cost: 1,
            p_cost: 1,
        },
    )
    .unwrap()
}
fn binding() -> VerdictBinding {
    VerdictBinding {
        purpose: "release-gate".into(),
        epoch: 7,
        issued_at: 1000,
        expires_at: 2000,
        caller: "dispatcher".into(),
        operation: "promote".into(),
        state_digest: "ab".repeat(32),
    }
}
fn verdict() -> GateVerdict {
    gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    )
}
fn direct(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    organelle().handle(&CallContext::new("dispatcher", vec![]), &NoHost, op, input)
}
#[test]
fn valid_semantics_preserved_wave159() {
    let k = ks();
    let sv = sign_verdict_bound(&k, KeyRole::Master, binding(), &verdict()).unwrap();
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, sv.signer_pubkey.clone(), binding(), || {
            1500
        })
        .unwrap();
    assert!(trust.verify(&sv).unwrap().admitted);
    let org = organelle_with_trust(trust);
    let out = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict": serde_json::to_value(&sv).unwrap()}),
        )
        .unwrap();
    assert_eq!(out["valid"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let field = format!("admin\u{2800}{}", "x".repeat(200));
    let mut input = json!({"signed_verdict": {}});
    input[field] = json!(true);
    let e = direct("verify_signed_verdict_bound", input).unwrap_err();
    assert!(!e.message.contains('\u{2800}'), "leaked {:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    // Extended-invisible binding identities were mintable.
    let k = ks();
    for caller in [
        "dispatcher\u{2800}",
        "dispatcher\u{e0001}",
        "dispatch\u{2028}er",
    ] {
        let mut b = binding();
        b.caller = caller.into();
        assert!(
            sign_verdict_bound(&k, KeyRole::Master, b, &verdict()).is_err(),
            "minted caller {caller:?}"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = direct("verify_signed_verdict_bound", json!({}))
        .unwrap_err()
        .message;
    assert!(m.contains("signed_verdict") && m.contains("missing"), "{m}");
    let m = direct(
        "verify_signed_verdict_bound",
        json!({"signed_verdict": null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("signed_verdict") && m.contains("null"), "{m}");
    let m = direct(
        "verify_signed_verdict_bound",
        json!({"signed_verdict": "x"}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("signed_verdict") && m.contains("string"), "{m}");
    let m = direct("verify_signed_verdict_bound", json!({"signed_verdict": []}))
        .unwrap_err()
        .message;
    assert!(m.contains("signed_verdict") && m.contains("array"), "{m}");
}
#[test]
fn non_object_and_core_blockers() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let e = direct("verify_signed_verdict_bound", v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
        assert_eq!(e.code, "rejected");
    }
    // Core: extended-invisible blockers were signed gate records.
    let k = ks();
    let mut v = verdict();
    v.admitted = false;
    v.blockers = vec!["blocked\u{2800}here".into()];
    assert!(sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err());
    v.blockers = vec!["\u{2800}".into()];
    assert!(sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "null"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    assert!(direct("verify_signed_verdict_bound\u{2800}", json!({})).is_err());
    let e = direct("verify_signed_verdict_bound\u{e0001}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0001}'), "{:?}", e.message);
}
