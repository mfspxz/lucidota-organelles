//! Wave64: closed schema defect; guard/property for fail-closed semantics.
//! Composition: 1 valid + 1 defect + 4 guard/property (no defects invented).
use ref_rsa::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        handle_op("encrypt", &json!({"message":65,"e":17,"n":3233})).unwrap()["ciphertext"],
        json!(2790)
    );
    assert_eq!(
        handle_op("decrypt", &json!({"ciphertext":2790,"d":2753,"n":3233})).unwrap()["message"],
        json!(65)
    );
}
#[test]
fn schema_closed_with_properties() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
        for f in c.input_schema["required"].as_array().unwrap() {
            assert!(
                c.input_schema["properties"]
                    .get(f.as_str().unwrap())
                    .is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn guard_cross_op_and_unknown_fields_rejected() {
    assert!(handle_op("encrypt", &json!({"message":65,"d":2753,"n":3233})).is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext":2790,"e":17,"n":3233})).is_err());
    assert!(handle_op(
        "encrypt",
        &json!({"message":65,"e":17,"n":3233,"padding":"oaep"})
    )
    .is_err());
}
#[test]
fn guard_integral_float_and_beyond_u64_rejected() {
    // Pinned pre-existing semantics (wave19): integral floats refused.
    assert!(handle_op("encrypt", &json!({"message":65.0,"e":17,"n":3233})).is_err());
    let big: serde_json::Value =
        serde_json::from_str(r#"{"message":65,"e":17,"n":18446744073709551616}"#).unwrap();
    assert!(handle_op("encrypt", &big).is_err());
}
#[test]
fn property_roundtrip_all_residues_small_modulus() {
    // p=61,q=53,e=17,d=2753,n=3233 textbook pair: every residue roundtrips.
    for m in 0..3233u64 {
        let c = handle_op("encrypt", &json!({"message":m,"e":17,"n":3233})).unwrap()["ciphertext"]
            .as_u64()
            .unwrap();
        let back = handle_op("decrypt", &json!({"ciphertext":c,"d":2753,"n":3233})).unwrap()
            ["message"]
            .as_u64()
            .unwrap();
        assert_eq!(back, m);
    }
}
#[test]
fn guard_unknown_op_not_found_padded_and_case() {
    for op in [" encrypt", "Encrypt", "encrypt ", ""] {
        assert_eq!(
            handle_op(op, &json!({"message":65,"e":17,"n":3233}))
                .unwrap_err()
                .code,
            "not_found",
            "{op:?}"
        );
    }
}
