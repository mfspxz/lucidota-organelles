//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use ref_keystore::willow::WillowProvenance;
use ref_keystore::{KdfParams, KeyRole, Keystore};
use serde_json::{json, Value};
fn light() -> KdfParams {
    KdfParams {
        m_cost_kib: 4096,
        t_cost: 1,
        p_cost: 1,
    }
}
fn direct(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_keystore::organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), op, input)
}
#[test]
fn valid_semantics_preserved_wave159() {
    let ks = Keystore::create_with_params("pw", light()).unwrap();
    ks.unlock_check().unwrap();
    let sig = ks.sign(KeyRole::Master, b"m").unwrap();
    use ed25519_dalek::Verifier;
    assert!(ks
        .pubkey(KeyRole::Master)
        .unwrap()
        .verify(b"m", &sig)
        .is_ok());
    let out = direct("roles", json!({})).unwrap();
    assert_eq!(out["roles"].as_array().unwrap().len(), 3);
    let w = WillowProvenance::from_seed([3u8; 32]);
    let tok = w.issue(b"msg");
    assert!(WillowProvenance::verify(&tok, &w.trust_roots(), tok.timestamp).is_ok());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let bad = format!("roles\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = direct(&bad, json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    let mut v = json!({});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{2800}".into(), json!(1));
    let m = direct("roles", v).unwrap_err().message;
    assert!(!m.contains('\u{2800}') && m.contains("bogus"), "{m}");
    // Format-label echo at load must not leak extended invisibles raw.
    let ks = Keystore::create_with_params("pw", light()).unwrap();
    let mut f: Value = serde_json::from_str(&ks.to_json().unwrap()).unwrap();
    f["kdf"] = json!(format!("argon2id\u{2800}{}", "x".repeat(200)));
    let m = match Keystore::from_json(&f.to_string(), "pw") {
        Ok(_) => panic!("bad kdf loaded"),
        Err(e) => e.to_string(),
    };
    assert!(!m.contains('\u{2800}'), "kdf echo leaked {m:?}");
    assert!(m.chars().count() < 160, "kdf echo unbounded {m:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(direct("roles", json!({})).is_ok());
    let m = direct("roles", json!({"tz": null})).unwrap_err().message;
    assert!(
        m.contains("unknown field") && m.contains("tz") && m.contains("null"),
        "{m}"
    );
    let m = direct("roles", json!({"tz": "utc"})).unwrap_err().message;
    assert!(m.contains("unknown field") && m.contains("string"), "{m}");
    let m = direct("roles", json!({"tz": 3})).unwrap_err().message;
    assert!(m.contains("number"), "{m}");
}
#[test]
fn non_object_and_core_unlock_all_roles() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = direct("roles", v).unwrap_err();
        assert!(
            e.message.contains("empty object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
        assert_eq!(e.code, "rejected");
    }
    // Core: unlock_check must fail when a non-first role is tampered,
    // not only when the first slot decrypts.
    let ks = Keystore::create_with_params("pw", light()).unwrap();
    let mut f: Value = serde_json::from_str(&ks.to_json().unwrap()).unwrap();
    let ct = f["keys"][1]["ciphertext"].as_str().unwrap().to_string();
    let flipped = format!(
        "{}{}",
        if ct.starts_with('0') { "1" } else { "0" },
        &ct[1..]
    );
    f["keys"][1]["ciphertext"] = json!(flipped);
    let tampered = Keystore::from_json(&f.to_string(), "pw").unwrap();
    assert!(
        tampered.unlock_check().is_err(),
        "tampered Personal slot passed unlock"
    );
    // Duplicate (salt, nonce) across roles is AEAD key+nonce reuse
    // under one passphrase; load must refuse it.
    let mut f: Value = serde_json::from_str(&ks.to_json().unwrap()).unwrap();
    f["keys"][1]["salt"] = f["keys"][0]["salt"].clone();
    f["keys"][1]["nonce"] = f["keys"][0]["nonce"].clone();
    assert!(
        Keystore::from_json(&f.to_string(), "pw").is_err(),
        "duplicate salt+nonce loaded"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_keystore::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "empty object", "missing"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    assert!(direct("roles\u{2800}", json!({})).is_err());
    let e = direct("roles\u{e0001}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0001}'), "{:?}", e.message);
}
