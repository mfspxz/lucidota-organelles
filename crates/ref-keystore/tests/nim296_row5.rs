//! NIM-296 row 5 (C1+C2), operator-gated key custody: synthetic passphrases
//! only; custody/rotation decision is Zack's, not decided here.
use ed25519_dalek::Verifier;
use ref_keystore::{KdfParams, KeyRole, Keystore};

fn light() -> KdfParams {
    KdfParams {
        m_cost_kib: 4096,
        t_cost: 1,
        p_cost: 1,
    }
}

#[test]
fn c1_r005_roundtrip_wrong_passphrase_and_empty_passphrase() {
    assert!(Keystore::create_with_params("", light()).is_err());
    let ks = Keystore::create_with_params("synthetic-pw", light()).unwrap();
    let json = ks.to_json().unwrap();
    let loaded = Keystore::from_json(&json, "synthetic-pw").unwrap();
    loaded.unlock_check().unwrap();
    for r in [KeyRole::Master, KeyRole::Personal, KeyRole::Void] {
        let sig = loaded.sign(r, b"msg").unwrap();
        loaded.pubkey(r).unwrap().verify(b"msg", &sig).unwrap();
    }
    let wrong = Keystore::from_json(&json, "wrong").unwrap();
    assert!(wrong.unlock_check().is_err());
    assert!(wrong.sign(KeyRole::Master, b"msg").is_err());
}

#[test]
fn c2_r005_tamper_transplant_and_structure_fail_closed() {
    let ks = Keystore::create_with_params("synthetic-pw", light()).unwrap();
    let json = ks.to_json().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();

    // Role transplant: Master ciphertext relabelled Personal (AAD binds role).
    let mut t = v.clone();
    t["keys"][0]["role"] = serde_json::json!("Personal");
    // (also creates duplicate Personal slot -> structural refusal either way)
    assert!(Keystore::from_json(&t.to_string(), "synthetic-pw").is_err());

    // Pubkey swap: advertised pubkey replaced with another role's.
    let mut t = v.clone();
    let other = t["keys"][1]["pubkey"].clone();
    t["keys"][0]["pubkey"] = other;
    // Wave123: duplicate pubkey across roles refused at load.
    assert!(
        Keystore::from_json(&t.to_string(), "synthetic-pw").is_err(),
        "pubkey swap must not load or sign"
    );

    // Ciphertext bitflip.
    let mut t = v.clone();
    let ct = t["keys"][0]["ciphertext"].as_str().unwrap().to_string();
    let flipped = format!(
        "{}{}",
        if ct.starts_with('0') { "1" } else { "0" },
        &ct[1..]
    );
    t["keys"][0]["ciphertext"] = serde_json::json!(flipped);
    let loaded = Keystore::from_json(&t.to_string(), "synthetic-pw").unwrap();
    assert!(loaded.sign(KeyRole::Master, b"m").is_err());

    // Unknown version / algorithm labels refused at load.
    v["version"] = serde_json::json!(99);
    assert!(Keystore::from_json(&v.to_string(), "synthetic-pw").is_err());
    let mut v2: serde_json::Value = serde_json::from_str(&json).unwrap();
    v2["kdf"] = serde_json::json!("pbkdf2");
    assert!(Keystore::from_json(&v2.to_string(), "synthetic-pw").is_err());

    // Duplicate role slot refused (no first-wins shadowing).
    let mut v3: serde_json::Value = serde_json::from_str(&json).unwrap();
    let dup = v3["keys"][0].clone();
    v3["keys"].as_array_mut().unwrap().push(dup);
    assert!(Keystore::from_json(&v3.to_string(), "synthetic-pw").is_err());
}
