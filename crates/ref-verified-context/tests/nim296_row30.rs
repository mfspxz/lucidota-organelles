//! NIM-296 row 30 (C1+C2): signature-earned execution context.
// Legacy sign/verify are deprecated (Q10); these tests pin their
// remaining behavior deliberately.
#![allow(deprecated)]
use pt_keystore::{KdfParams, KeyRole, Keystore};
use ref_verified_context::{
    sign_verdict, sign_verdict_bound, verified_context, verify_signed_verdict,
    verify_signed_verdict_bound, VerdictBinding,
};
fn ks() -> Keystore {
    Keystore::create_with_params(
        "synthetic",
        KdfParams {
            m_cost_kib: 4096,
            t_cost: 1,
            p_cost: 1,
        },
    )
    .unwrap()
}
#[test]
fn c1_r030_valid_kernel_sig_earns_context_and_verdict_roundtrips() {
    let ks = ks();
    let msg = b"kernel-message";
    let sig = ks.sign(KeyRole::Master, msg).unwrap().to_bytes();
    let ctx = verified_context(&ks, KeyRole::Master, msg, &sig, 200, 1_750_000_000, 12).unwrap();
    assert!(ctx.kernel_signature_valid);
    let verdict = pt_forged::gate("golden path regression gate passes", "VERIFIED", true);
    let signed = sign_verdict(&ks, KeyRole::Master, &verdict).unwrap();
    assert_eq!(verify_signed_verdict(&signed).unwrap(), verdict);
}
#[test]
fn c2_r030_wrong_sig_yields_false_and_tampered_verdict_refused() {
    let ks = ks();
    let sig = ks
        .sign(KeyRole::Master, b"other-message")
        .unwrap()
        .to_bytes();
    let ctx = verified_context(&ks, KeyRole::Master, b"kernel-message", &sig, 200, 0, 12).unwrap();
    assert!(
        !ctx.kernel_signature_valid,
        "wrong sig must not earn context"
    );
    let verdict = pt_forged::gate("golden path regression gate passes", "VERIFIED", true);
    let mut signed = sign_verdict(&ks, KeyRole::Master, &verdict).unwrap();
    signed.verdict_json = signed
        .verdict_json
        .replace("\"admitted\":true", "\"admitted\":false");
    assert!(verify_signed_verdict(&signed).is_err());
    // Zero signature never valid.
    let ctx = verified_context(
        &ks,
        KeyRole::Master,
        b"kernel-message",
        &[0u8; 64],
        200,
        0,
        12,
    )
    .unwrap();
    assert!(!ctx.kernel_signature_valid);
}

fn binding() -> VerdictBinding {
    VerdictBinding {
        purpose: "release-gate".into(),
        epoch: 7,
        issued_at: 1_000,
        expires_at: 2_000,
        caller: "dispatcher".into(),
        operation: "promote".into(),
        state_digest: "ab".repeat(32),
    }
}
#[test]
fn c3_r030_widened_binding_refused_at_mint_and_verify() {
    let ks = ks();
    let verdict = pt_forged::gate("golden path regression gate passes", "VERIFIED", true);
    // Positive control.
    let signed = sign_verdict_bound(&ks, KeyRole::Master, binding(), &verdict).unwrap();
    assert!(verify_signed_verdict_bound(&signed, &binding(), 1_500).is_ok());
    // Negative: each widening refused at mint.
    for mutate in [
        |b: &mut VerdictBinding| b.purpose = "  ".into(),
        |b: &mut VerdictBinding| b.caller = String::new(),
        |b: &mut VerdictBinding| b.operation = String::new(),
        |b: &mut VerdictBinding| b.state_digest = "ab".into(),
        |b: &mut VerdictBinding| b.state_digest = "zz".repeat(32),
        |b: &mut VerdictBinding| b.expires_at = b.issued_at,
    ] {
        let mut b = binding();
        mutate(&mut b);
        assert!(sign_verdict_bound(&ks, KeyRole::Master, b, &verdict).is_err());
    }
    // Negative: a packet carrying a widened binding refuses at verify
    // even when expected matches it exactly (validation precedes sig).
    let mut widened = signed.clone();
    widened.binding.caller = String::new();
    assert!(verify_signed_verdict_bound(&widened, &widened.binding.clone(), 1_500).is_err());
}
