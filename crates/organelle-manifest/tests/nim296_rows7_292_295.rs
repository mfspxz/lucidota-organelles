//! NIM-296 rows 7 / 292 / 295 (C1+C2 each): manifest validation,
//! canonical hashing, identity pin + authority resolution.
use organelle_manifest::*;
use serde_json::json;

fn manifest_json() -> serde_json::Value {
    json!({
        "schema_version": "1", "name": "probe", "codon": "pb", "version": "1.0.0",
        "description": "probe",
        "contracts": [
            {"op":"ping","description":"ping","input_schema":{"type":"object"}},
            {"op":"armed","description":"gated","input_schema":{"type":"object"},
             "mutation_class":"write","required_capability":"probe.armed"}
        ],
        "authority": {"mutation_class":"read_only","declared_valence":"candidate",
                      "required_capability":null,"granted_capabilities":[]},
        "transports": ["native"],
        "receipt_policy": {"content_addressed":true,"algorithm":"sha256","chain":true}
    })
}

#[test]
fn c1_r007_valid_manifest_validates() {
    let m = validate_manifest_json(&manifest_json()).unwrap();
    assert_eq!(m.codon, "pb");
    assert!(m.contract("ping").is_some());
}

#[test]
fn c2_r007_mutating_without_capability_and_dup_op_refused() {
    let mut v = manifest_json();
    v["contracts"][1]["required_capability"] = serde_json::Value::Null;
    assert!(
        validate_manifest_json(&v).is_err(),
        "write op without capability"
    );
    let mut v = manifest_json();
    v["contracts"][1]["op"] = json!("ping");
    assert!(validate_manifest_json(&v).is_err(), "duplicate op");
    let mut v = manifest_json();
    v["receipt_policy"]["chain"] = json!(false);
    assert!(validate_manifest_json(&v).is_err(), "unchained receipts");
    let mut v = manifest_json();
    v["codon"] = json!("toolong");
    assert!(validate_manifest_json(&v).is_err(), "bad codon");
    let mut v = manifest_json();
    v["schema_version"] = json!("2");
    assert!(validate_manifest_json(&v).is_err(), "bad schema version");
}

#[test]
fn c1_r292_canonical_hash_key_order_invariant() {
    let a = json!({"b": 1, "a": {"d": [1, 2], "c": "x"}});
    let b = json!({"a": {"c": "x", "d": [1, 2]}, "b": 1});
    assert_eq!(
        canonical_json_checked(&a).unwrap(),
        canonical_json_checked(&b).unwrap()
    );
    assert_eq!(
        hash_value_checked(&a).unwrap(),
        hash_value_checked(&b).unwrap()
    );
    // Control chars use short escapes, not \u00XX (canon D1).
    assert_eq!(canonical_json(&json!("a\u{8}b\u{c}c")), "\"a\\bb\\fc\"");
}

#[test]
fn c2_r292_float_and_big_u64_refused_checked_total_injective() {
    assert!(hash_value_checked(&json!(1.5)).is_err());
    assert!(hash_value_checked(&json!(u64::MAX)).is_err());
    assert!(hash_value_checked(&json!({"nested": [1.0]})).is_err());
    // Total encoding: distinct values never collide, incl. tag forgery.
    let float = hash_value_total(&json!(1.5));
    let forged = hash_value_total(&json!({"$canon_f64_bits": "3ff8000000000000"}));
    assert_ne!(
        float, forged,
        "caller tag object must not collide with float"
    );
    assert_ne!(
        hash_value_total(&json!(-0.0)),
        hash_value_total(&json!(0.0))
    );
    assert_ne!(
        hash_value_total(&json!(u64::MAX)),
        hash_value_total(&json!({"$canon_u64": u64::MAX.to_string()}))
    );
    // In-domain digest unchanged by total encoding.
    assert_eq!(
        hash_value_total(&json!({"a": 1})),
        hash_value_checked(&json!({"a": 1})).unwrap()
    );
}

#[test]
fn c1_r295_identity_pin_and_authority_override() {
    let m = validate_manifest_json(&manifest_json()).unwrap();
    let id = m.tool_identity();
    assert_eq!(id.fqn, "probe@1.0.0");
    let pin = ToolIdentityPin {
        fqn: id.fqn.clone(),
        digest: id.digest.clone(),
    };
    m.verify_identity_pin(&pin).unwrap();
    let (mc, cap) = m.authority_for("armed");
    assert_eq!(mc, MutationClass::Write);
    assert_eq!(cap, Some("probe.armed"));
    let (mc, cap) = m.authority_for("ping");
    assert_eq!(mc, MutationClass::ReadOnly);
    assert_eq!(cap, None);
}

#[test]
fn c2_r295_tampered_manifest_breaks_pin() {
    let m = validate_manifest_json(&manifest_json()).unwrap();
    let id = m.tool_identity();
    let pin = ToolIdentityPin {
        fqn: id.fqn,
        digest: id.digest,
    };
    let mut v = manifest_json();
    v["contracts"][1]["required_capability"] = json!("probe.other");
    let m2 = validate_manifest_json(&v).unwrap();
    assert!(
        m2.verify_identity_pin(&pin).is_err(),
        "capability swap breaks digest pin"
    );
    let bad_pin = ToolIdentityPin {
        fqn: "probe@9.9.9".into(),
        digest: pin.digest.clone(),
    };
    assert!(m.verify_identity_pin(&bad_pin).is_err());
}
