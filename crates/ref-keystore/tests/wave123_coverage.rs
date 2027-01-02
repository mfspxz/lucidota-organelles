// Wave123: ref-keystore (21 tests at wave start).
use organelle_host::{CallContext, Host};
use ref_keystore::willow::{WillowError, WillowProvenance, WillowTrust};
use ref_keystore::{KdfParams, KeyRole, Keystore};
use serde_json::{json, Value};
fn light() -> KdfParams {
    KdfParams {
        m_cost_kib: 4096,
        t_cost: 1,
        p_cost: 1,
    }
}
fn file_json() -> Value {
    let ks = Keystore::create_with_params("pw", light()).unwrap();
    serde_json::from_str(&ks.to_json().unwrap()).unwrap()
}
#[test]
fn valid_semantics_preserved() {
    let ks = Keystore::create_with_params("pw", light()).unwrap();
    let sig = ks.sign(KeyRole::Master, b"m").unwrap();
    use ed25519_dalek::Verifier;
    assert!(ks
        .pubkey(KeyRole::Master)
        .unwrap()
        .verify(b"m", &sig)
        .is_ok());
    let out = ref_keystore::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "roles",
            json!({}),
        )
        .unwrap();
    assert_eq!(out["roles"].as_array().unwrap().len(), 3);
    let w = WillowProvenance::from_seed([3u8; 32]);
    let tok = w.issue(b"msg");
    let now = tok.timestamp;
    assert!(WillowProvenance::verify(&tok, &w.trust_roots(), now).is_ok());
}
#[test]
fn organelle_roles_input_closed_and_op_echo_masked() {
    let org = ref_keystore::organelle();
    for inp in [json!({"admin": true}), json!([1]), json!(null), json!("x")] {
        let e = org
            .handle(&CallContext::new("t", vec![]), &*Host::new(), "roles", inp)
            .unwrap_err();
        assert_eq!(e.code, "rejected", "{e:?}");
    }
    let e = org
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            &format!("op\u{202e}{}", "y".repeat(200)),
            json!({}),
        )
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    let m = org.manifest();
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}
#[test]
fn from_json_unknown_fields_and_incomplete_slots_rejected() {
    let mut v = file_json();
    v["kdf_param"] = json!({"m_cost_kib": 4096, "t_cost": 1, "p_cost": 1});
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "unknown top field ignored"
    );
    let mut v = file_json();
    v["keys"][0]["admin"] = json!(true);
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "unknown key field ignored"
    );
    let mut v = file_json();
    v["kdf_params"]["extra"] = json!(1);
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "unknown kdf field ignored"
    );
    let mut v = file_json();
    v["keys"] = json!([]);
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "empty keystore loaded"
    );
    let mut v = file_json();
    v["keys"].as_array_mut().unwrap().pop();
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "missing role loaded"
    );
    let mut v = file_json();
    let pk = v["keys"][0]["pubkey"].clone();
    v["keys"][1]["pubkey"] = pk;
    assert!(
        Keystore::from_json(&v.to_string(), "pw").is_err(),
        "duplicate pubkey across roles loaded"
    );
}
#[test]
fn kdf_params_bounded_weak_and_huge() {
    assert!(
        Keystore::create_with_params(
            "pw",
            KdfParams {
                m_cost_kib: 8,
                t_cost: 1,
                p_cost: 1
            }
        )
        .is_err(),
        "weak kdf minted"
    );
    assert!(Keystore::create_with_params(
        "pw",
        KdfParams {
            m_cost_kib: u32::MAX,
            t_cost: 1,
            p_cost: 1
        }
    )
    .is_err());
    for (k, val) in [
        ("m_cost_kib", json!(u32::MAX)),
        ("t_cost", json!(100000)),
        ("p_cost", json!(100000)),
        ("m_cost_kib", json!(8)),
    ] {
        let mut v = file_json();
        v["kdf_params"][k] = val;
        assert!(
            Keystore::from_json(&v.to_string(), "pw").is_err(),
            "kdf {k} unbounded at load"
        );
    }
}
#[test]
fn key_material_canonical_shapes_at_load() {
    let cases: Vec<(&str, Value)> = vec![
        ("pubkey", json!("AB".repeat(32))),
        ("pubkey", json!("ab".repeat(31))),
        ("salt", json!("aabb")),
        ("salt", json!("zz".repeat(16))),
        ("nonce", json!("ab".repeat(23))),
        ("ciphertext", json!("ab".repeat(47))),
        ("ciphertext", json!("AB".repeat(48))),
    ];
    for (field, val) in cases {
        let mut v = file_json();
        v["keys"][0][field] = val;
        assert!(
            Keystore::from_json(&v.to_string(), "pw").is_err(),
            "{field} shape admitted at load"
        );
    }
}
#[test]
fn willow_canonical_weak_and_bounded() {
    let w = WillowProvenance::from_seed([3u8; 32]);
    let mut trust = WillowTrust::new();
    assert!(
        trust.pin(0, &w.pubkey_hex().to_uppercase()).is_err(),
        "uppercase pin admitted"
    );
    assert!(trust.pin(0, &"00".repeat(32)).is_err(), "weak pin admitted");
    let tok = w.issue(b"msg");
    let now = tok.timestamp;
    let mut t = tok.clone();
    t.attestation_hex = t.attestation_hex.to_uppercase();
    assert_eq!(
        WillowProvenance::verify(&t, &w.trust_roots(), now),
        Err(WillowError::BadSignature)
    );
    let mut t = tok.clone();
    t.attester_pubkey_hex = t.attester_pubkey_hex.to_uppercase();
    assert_eq!(
        WillowProvenance::verify(&t, &w.trust_roots(), now),
        Err(WillowError::BadKey)
    );
    let mut t = tok.clone();
    t.message = vec![b'x'; 1_000_001];
    assert!(
        WillowProvenance::verify(&t, &w.trust_roots(), now).is_err(),
        "oversized message verified"
    );
    let mut t = tok;
    t.timestamp = -1;
    let mut historical = w.trust_roots();
    historical.max_age_secs = None;
    assert!(
        WillowProvenance::verify(&t, &historical, now).is_err(),
        "negative timestamp admitted"
    );
}
