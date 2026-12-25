//! NIM-296 row 30 (C1+C2): signature-earned execution context.
use pt_keystore::{KdfParams, KeyRole, Keystore};
use ref_verified_context::{sign_verdict, verified_context, verify_signed_verdict};
fn ks() -> Keystore {
    Keystore::create_with_params("synthetic", KdfParams { m_cost_kib: 4096, t_cost: 1, p_cost: 1 }).unwrap()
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
    let sig = ks.sign(KeyRole::Master, b"other-message").unwrap().to_bytes();
    let ctx = verified_context(&ks, KeyRole::Master, b"kernel-message", &sig, 200, 0, 12).unwrap();
    assert!(!ctx.kernel_signature_valid, "wrong sig must not earn context");
    let verdict = pt_forged::gate("golden path regression gate passes", "VERIFIED", true);
    let mut signed = sign_verdict(&ks, KeyRole::Master, &verdict).unwrap();
    signed.verdict_json = signed.verdict_json.replace("\"admitted\":true", "\"admitted\":false");
    assert!(verify_signed_verdict(&signed).is_err());
    // Zero signature never valid.
    let ctx = verified_context(&ks, KeyRole::Master, b"kernel-message", &[0u8; 64], 200, 0, 12).unwrap();
    assert!(!ctx.kernel_signature_valid);
}
