#![allow(deprecated)]
use organelle_host::{CallContext, HostRef, OrganelleError};
use pt_forged::gate;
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
        "wave57",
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
fn signed() -> (Keystore, SignedVerdictBound) {
    let k = ks();
    let v = gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    );
    let s = sign_verdict_bound(&k, KeyRole::Master, binding(), &v).unwrap();
    (k, s)
}
fn clock() -> u64 {
    1500
}
#[test]
fn valid_bound_verdict_preserved() {
    let (_k, s) = signed();
    assert!(verify_signed_verdict_bound(&s, &binding(), 1500).is_ok());
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, s.signer_pubkey.clone(), binding(), clock)
            .unwrap();
    let org = organelle_with_trust(trust);
    let out = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict":serde_json::to_value(&s).unwrap()}),
        )
        .unwrap();
    assert_eq!(out["valid"], json!(true), "{out}");
}
#[test]
fn unknown_fields_rejected_top_and_nested() {
    let (_k, s) = signed();
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, s.signer_pubkey.clone(), binding(), clock)
            .unwrap();
    let org = organelle_with_trust(trust);
    let pkt = serde_json::to_value(&s).unwrap();
    assert!(org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict":pkt.clone(),"admin":true})
        )
        .is_err());
    let mut nested = pkt.clone();
    nested["admin"] = json!(true);
    assert!(org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict":nested})
        )
        .is_err());
    let mut nb = pkt;
    nb["binding"]["admin"] = json!(true);
    assert!(org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict":nb})
        )
        .is_err());
    // direct deserialize of the packet types is closed too
    let mut legacy = json!({"verdict_json":"{}","signer_role":"Master","signer_pubkey":"ab","signature":"cd","admin":true});
    assert!(serde_json::from_value::<SignedVerdict>(legacy.clone()).is_err());
    legacy.as_object_mut().unwrap().remove("admin");
    assert!(serde_json::from_value::<SignedVerdict>(legacy).is_ok());
}
#[test]
fn padded_or_overlong_binding_fields_rejected_at_mint() {
    let k = ks();
    let v = gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    );
    for mutate in [
        |b: &mut VerdictBinding| b.purpose = " release-gate".into(),
        |b: &mut VerdictBinding| b.caller = "dispatcher ".into(),
        |b: &mut VerdictBinding| b.operation = "promote\n".into(),
        |b: &mut VerdictBinding| b.purpose = "x".repeat(257),
        |b: &mut VerdictBinding| b.state_digest = format!(" {}", "ab".repeat(32)),
        |b: &mut VerdictBinding| b.state_digest = "AB".repeat(32),
    ] {
        let mut b = binding();
        mutate(&mut b);
        assert!(sign_verdict_bound(&k, KeyRole::Master, b, &v).is_err());
    }
}
#[test]
fn unbounded_validity_window_rejected() {
    let k = ks();
    let v = gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    );
    let mut b = binding();
    b.issued_at = 0;
    b.expires_at = u64::MAX;
    assert!(sign_verdict_bound(&k, KeyRole::Master, b, &v).is_err());
    let mut b = binding();
    b.expires_at = b.issued_at + 366 * 24 * 3600 + 1;
    assert!(sign_verdict_bound(&k, KeyRole::Master, b, &v).is_err());
    // exactly 366 days remains mintable
    let mut b = binding();
    b.expires_at = b.issued_at + 366 * 24 * 3600;
    assert!(sign_verdict_bound(&k, KeyRole::Master, b, &v).is_ok());
}
#[test]
fn oversized_verdict_rejected_at_mint() {
    let k = ks();
    let mut v = gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    );
    v.blockers = vec!["x".repeat(1_000_001)];
    assert!(sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err());
    assert!(sign_verdict(&k, KeyRole::Master, &v).is_err());
}
#[test]
fn noncanonical_key_material_rejected() {
    let (_k, s) = signed();
    // uppercase pubkey: pinned comparison was case-insensitive, signature still decoded
    let mut up = s.clone();
    up.signer_pubkey = up.signer_pubkey.to_ascii_uppercase();
    assert!(verify_signed_verdict_bound_pinned(
        &up,
        &binding(),
        1500,
        KeyRole::Master,
        &s.signer_pubkey
    )
    .is_err());
    let mut us = s.clone();
    us.signature = us.signature.to_ascii_uppercase();
    assert!(verify_signed_verdict_bound(&us, &binding(), 1500).is_err());
    // padded pinned pubkey at enrollment was silently trimmed
    assert!(
        HostVerdictTrust::new(KeyRole::Master, format!(" {} ", s.signer_pubkey), binding())
            .is_err()
    );
    assert!(HostVerdictTrust::new(
        KeyRole::Master,
        s.signer_pubkey.to_ascii_uppercase(),
        binding()
    )
    .is_err());
}
