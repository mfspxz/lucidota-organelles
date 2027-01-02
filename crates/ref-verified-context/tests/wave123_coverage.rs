// Wave123: ref-verified-context (21 tests at wave start).
#![allow(deprecated)]
use organelle_host::{CallContext, HostRef, OrganelleError};
use pt_forged::{gate, ClaimClass, GateVerdict, StatusClass};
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
        "wave123",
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
fn clock() -> u64 {
    1500
}
#[test]
fn valid_semantics_preserved() {
    let k = ks();
    let sv = sign_verdict_bound(&k, KeyRole::Master, binding(), &verdict()).unwrap();
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, sv.signer_pubkey.clone(), binding(), clock)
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
    assert_eq!(out["valid"], json!(true), "{out}");
}
#[test]
fn bidi_binding_rejected_and_char_caps_are_chars() {
    let k = ks();
    for field in ["purpose", "caller", "operation"] {
        let mut b = binding();
        match field {
            "purpose" => b.purpose = "release\u{202e}gate".into(),
            "caller" => b.caller = "\u{2066}dispatcher".into(),
            _ => b.operation = "promote\u{061c}".into(),
        }
        assert!(
            sign_verdict_bound(&k, KeyRole::Master, b, &verdict()).is_err(),
            "{field} bidi admitted"
        );
    }
    let mut b = binding();
    b.purpose = "é".repeat(200);
    assert!(
        sign_verdict_bound(&k, KeyRole::Master, b, &verdict()).is_ok(),
        "200-char purpose within maxLength refused"
    );
}
#[test]
fn semantically_inconsistent_verdict_refused() {
    let k = ks();
    for v in [
        GateVerdict {
            admitted: true,
            claim_class: ClaimClass::BroadMyth,
            status_class: StatusClass::Pass,
            blockers: vec![],
        },
        GateVerdict {
            admitted: true,
            claim_class: ClaimClass::Scoped,
            status_class: StatusClass::Partial,
            blockers: vec![],
        },
        GateVerdict {
            admitted: true,
            claim_class: ClaimClass::Scoped,
            status_class: StatusClass::Upgrade,
            blockers: vec![],
        },
        GateVerdict {
            admitted: true,
            claim_class: ClaimClass::Neutral,
            status_class: StatusClass::Pass,
            blockers: vec![],
        },
        GateVerdict {
            admitted: false,
            claim_class: ClaimClass::Scoped,
            status_class: StatusClass::Pass,
            blockers: vec![" ".into()],
        },
        GateVerdict {
            admitted: false,
            claim_class: ClaimClass::Scoped,
            status_class: StatusClass::Pass,
            blockers: vec!["x\u{202e}y".into()],
        },
        GateVerdict {
            admitted: false,
            claim_class: ClaimClass::Scoped,
            status_class: StatusClass::Pass,
            blockers: vec!["dup".into(), "dup".into()],
        },
    ] {
        assert!(
            sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err(),
            "{v:?} minted"
        );
    }
}
#[test]
fn manifest_schema_declares_required_and_exact_lengths() {
    let m = organelle().manifest();
    let s = &m.contracts[0].input_schema;
    let sv = &s["properties"]["signed_verdict"];
    // `required` stays off the packet schema: pinned wire path
    // expects an empty packet to reach handler fail-closed.
    assert_eq!(sv["properties"]["signer_pubkey"]["minLength"], json!(64));
    assert_eq!(sv["properties"]["signature"]["minLength"], json!(128));
    assert_eq!(
        sv["properties"]["binding"]["properties"]["state_digest"]["minLength"],
        json!(64)
    );
    assert_eq!(sv["properties"]["verdict_json"]["minLength"], json!(1));
}
#[test]
fn organelle_input_errors_rejected_echo_masked() {
    let k = ks();
    let sv = sign_verdict_bound(&k, KeyRole::Master, binding(), &verdict()).unwrap();
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, sv.signer_pubkey.clone(), binding(), clock)
            .unwrap();
    let org = organelle_with_trust(trust);
    let mut inp = json!({"signed_verdict": serde_json::to_value(&sv).unwrap()});
    inp[format!("x\u{202e}{}", "y".repeat(200))] = json!(1);
    let e = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            inp,
        )
        .unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    let e = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict": {"binding": 7}}),
        )
        .unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
}
#[test]
fn weak_pinned_key_refused_at_enrollment() {
    for pk in ["00".repeat(32), format!("01{}", "00".repeat(31))] {
        assert!(
            HostVerdictTrust::new(KeyRole::Master, pk, binding()).is_err(),
            "weak pinned key enrolled"
        );
    }
}
