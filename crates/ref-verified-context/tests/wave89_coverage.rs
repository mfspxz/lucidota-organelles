// Wave89: ref-verified-context (15 tests at wave start).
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
        "wave89",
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
fn hexenc(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// Sign an arbitrary verdict_json under the bound payload (signer-side forgery
/// of packet contents with a real key: verify must still refuse bad packets).
fn sign_raw(k: &Keystore, verdict_json: &str) -> SignedVerdictBound {
    let b = binding();
    fn field(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    let mut payload = Vec::new();
    field(&mut payload, BOUND_DOMAIN.as_bytes());
    field(&mut payload, b.purpose.as_bytes());
    field(&mut payload, &b.epoch.to_be_bytes());
    field(&mut payload, &b.issued_at.to_be_bytes());
    field(&mut payload, &b.expires_at.to_be_bytes());
    field(&mut payload, b.caller.as_bytes());
    field(&mut payload, b.operation.as_bytes());
    field(&mut payload, b.state_digest.as_bytes());
    field(&mut payload, format!("{:?}", KeyRole::Master).as_bytes());
    field(&mut payload, verdict_json.as_bytes());
    let sig = k.sign(KeyRole::Master, &payload).unwrap();
    SignedVerdictBound {
        binding: b,
        verdict_json: verdict_json.to_string(),
        signer_role: KeyRole::Master,
        signer_pubkey: hexenc(&k.pubkey(KeyRole::Master).unwrap().to_bytes()),
        signature: hexenc(&sig.to_bytes()),
    }
}
#[test]
fn valid_semantics_preserved() {
    let k = ks();
    let s = sign_verdict_bound(&k, KeyRole::Master, binding(), &verdict()).unwrap();
    let v = verify_signed_verdict_bound(&s, &binding(), 1500).unwrap();
    assert!(v.admitted);
    let raw = sign_raw(&k, &serde_json::to_string(&verdict()).unwrap());
    assert!(verify_signed_verdict_bound(&raw, &binding(), 1500).is_ok());
}
#[test]
fn invisible_padding_binding_rejected() {
    let k = ks();
    for mutate in [
        |b: &mut VerdictBinding| b.purpose = "\u{feff}release-gate".into(),
        |b: &mut VerdictBinding| b.caller = "dispatcher\u{200b}".into(),
        |b: &mut VerdictBinding| b.operation = "\u{2060}promote".into(),
    ] {
        let mut b = binding();
        mutate(&mut b);
        assert!(sign_verdict_bound(&k, KeyRole::Master, b, &verdict()).is_err());
    }
}
#[test]
fn verdict_json_must_be_canonical_exact_keys() {
    let k = ks();
    let canon = serde_json::to_string(&verdict()).unwrap();
    // unknown field inside signed verdict_json
    let mut obj: Value = serde_json::from_str(&canon).unwrap();
    obj["admin"] = json!(true);
    assert!(
        verify_signed_verdict_bound(&sign_raw(&k, &obj.to_string()), &binding(), 1500).is_err(),
        "unknown verdict field"
    );
    // duplicate keys (serde last-wins would flip admitted)
    let dup = format!("{{\"admitted\":false,{}", &canon[1..]);
    assert!(
        verify_signed_verdict_bound(&sign_raw(&k, &dup), &binding(), 1500).is_err(),
        "duplicate keys"
    );
    // non-canonical whitespace / key order
    let spaced = canon.replace("\":", "\": ");
    assert!(
        verify_signed_verdict_bound(&sign_raw(&k, &spaced), &binding(), 1500).is_err(),
        "non-canonical bytes"
    );
}
#[test]
fn inconsistent_verdict_refused_at_mint_and_verify() {
    let k = ks();
    let mut v = verdict();
    v.admitted = true;
    v.blockers = vec!["broad_unscoped_overclaim".into()];
    assert!(
        sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err(),
        "mint admitted+blockers"
    );
    let raw = sign_raw(&k, &serde_json::to_string(&v).unwrap());
    assert!(
        verify_signed_verdict_bound(&raw, &binding(), 1500).is_err(),
        "verify admitted+blockers"
    );
    let mut v = verdict();
    v.admitted = false;
    v.blockers = vec![];
    assert!(
        sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err(),
        "mint blocked without blockers"
    );
    // blocker list itself bounded
    let mut v = verdict();
    v.admitted = false;
    v.blockers = (0..10_000).map(|i| format!("b{i}")).collect();
    assert!(
        sign_verdict_bound(&k, KeyRole::Master, binding(), &v).is_err(),
        "unbounded blockers"
    );
}
#[test]
fn organelle_echoes_bounded_and_budget_before_clone() {
    let k = ks();
    let s = sign_verdict_bound(&k, KeyRole::Master, binding(), &verdict()).unwrap();
    let trust =
        HostVerdictTrust::with_clock(KeyRole::Master, s.signer_pubkey.clone(), binding(), clock)
            .unwrap();
    let org = organelle_with_trust(trust);
    let big = "x".repeat(5000);
    let e = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            &format!("op{big}"),
            json!({}),
        )
        .unwrap_err();
    assert!(e.message.len() <= 128, "op echo {}", e.message.len());
    let mut inp = json!({"signed_verdict": serde_json::to_value(&s).unwrap()});
    inp[format!("f{big}")] = json!(1);
    let e = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            inp,
        )
        .unwrap_err();
    assert!(e.message.len() <= 160, "field echo {}", e.message.len());
    // oversized verdict_json refused by budget before whole-packet clone/deserialize
    let mut pkt = serde_json::to_value(&s).unwrap();
    pkt["verdict_json"] = json!("x".repeat(5_000_000));
    let e = org
        .handle(
            &CallContext::new("dispatcher", vec![]),
            &NoHost,
            "verify_signed_verdict_bound",
            json!({"signed_verdict": pkt}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("budget") || e.message.contains("exceeds"),
        "{}",
        e.message
    );
    assert!(e.message.len() <= 256);
}
#[test]
fn manifest_schema_declares_packet_shape() {
    let m = organelle().manifest();
    let s = &m.contracts[0].input_schema;
    assert_eq!(s["additionalProperties"], json!(false));
    let sv = &s["properties"]["signed_verdict"];
    assert_eq!(sv["additionalProperties"], json!(false), "{sv}");
    assert!(sv["properties"].get("verdict_json").is_some(), "{sv}");
    assert!(sv["properties"].get("binding").is_some(), "{sv}");
    assert_eq!(
        sv["properties"]["verdict_json"]["maxLength"],
        json!(1_000_000)
    );
}
