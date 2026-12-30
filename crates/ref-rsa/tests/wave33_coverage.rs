use ref_rsa::handle_op;
use serde_json::json;
#[test]
fn exact_vectors() {
    assert_eq!(
        handle_op("encrypt", &json!({"message":123,"e":456,"n":1000})).unwrap()["ciphertext"],
        json!(561)
    );
    assert_eq!(
        handle_op("encrypt", &json!({"message":2,"e":u64::MAX,"n":3233})).unwrap()["ciphertext"],
        json!(438)
    );
}
#[test]
fn roundtrip_property() {
    for msg in [0u64, 1, 42, 999, 3232] {
        let c = handle_op("encrypt", &json!({"message":msg,"e":17,"n":3233})).unwrap()
            ["ciphertext"]
            .clone();
        assert_eq!(
            handle_op("decrypt", &json!({"ciphertext":c,"d":2753,"n":3233})).unwrap()["message"],
            json!(msg)
        );
    }
}
#[test]
fn identity_exponent_rejected() {
    // e=1/d=1 is the identity map: plaintext out = plaintext in.
    assert!(handle_op("encrypt", &json!({"message":65,"e":1,"n":3233})).is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext":65,"d":1,"n":3233})).is_err());
}
#[test]
fn tiny_modulus_rejected() {
    // n<=3: every residue is a fixed point of any exponent.
    for n in [2u64, 3] {
        assert!(
            handle_op("encrypt", &json!({"message":1,"e":17,"n":n})).is_err(),
            "n={n}"
        );
        assert!(
            handle_op("decrypt", &json!({"ciphertext":1,"d":17,"n":n})).is_err(),
            "n={n}"
        );
    }
}
#[test]
fn unknown_field_rejected_not_ignored() {
    assert!(handle_op("encrypt", &json!({"message":65,"e":17,"n":3233,"ee":3})).is_err());
    assert!(handle_op(
        "decrypt",
        &json!({"ciphertext":65,"d":2753,"n":3233,"message":1})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
    for bad in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("encrypt", &bad).is_err());
    }
}
