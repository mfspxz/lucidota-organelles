use ref_rsa::handle_op;
use serde_json::json;

#[test]
fn encrypt_exact() {
    // Classic textbook vector: p=61 q=53 n=3233 e=17, 65^17 mod 3233 = 2790.
    let out = handle_op("encrypt", &json!({"message": 65, "e": 17, "n": 3233})).unwrap();
    assert_eq!(out["ciphertext"], json!(2790));
    assert_eq!(
        handle_op("encrypt", &json!({"message": 0, "e": 17, "n": 3233})).unwrap()["ciphertext"],
        json!(0)
    );
    assert_eq!(
        handle_op("encrypt", &json!({"message": 1, "e": 17, "n": 3233})).unwrap()["ciphertext"],
        json!(1)
    );
    assert_eq!(
        handle_op("encrypt", &json!({"message": 2, "e": 10, "n": 1000})).unwrap()["ciphertext"],
        json!(24)
    );
}

#[test]
fn decrypt_exact_roundtrip() {
    let out = handle_op(
        "decrypt",
        &json!({"ciphertext": 2790, "d": 2753, "n": 3233}),
    )
    .unwrap();
    assert_eq!(out["message"], json!(65));
    for m in [0u64, 1, 2, 65, 1234, 3232] {
        let c = handle_op("encrypt", &json!({"message": m, "e": 17, "n": 3233})).unwrap()
            ["ciphertext"]
            .clone();
        let back = handle_op("decrypt", &json!({"ciphertext": c, "d": 2753, "n": 3233})).unwrap();
        assert_eq!(back["message"], json!(m), "m={m}");
    }
}

#[test]
fn large_modulus_no_overflow() {
    // n = 2^64-1: (n-1)^2 mod n = 1, 2^64 mod n = 1; u128 products must not wrap.
    let n = u64::MAX;
    assert_eq!(
        handle_op("encrypt", &json!({"message": n - 1, "e": 2, "n": n})).unwrap()["ciphertext"],
        json!(1)
    );
    assert_eq!(
        handle_op("encrypt", &json!({"message": 2, "e": 64, "n": n})).unwrap()["ciphertext"],
        json!(1)
    );
    assert_eq!(
        handle_op("decrypt", &json!({"ciphertext": n - 1, "d": 3, "n": n})).unwrap()["message"],
        json!(n - 1)
    );
}

#[test]
fn range_rejected() {
    assert!(handle_op("encrypt", &json!({"message": 3233, "e": 17, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": 0, "e": 17, "n": 0})).is_err());
    assert!(handle_op(
        "decrypt",
        &json!({"ciphertext": 3233, "d": 2753, "n": 3233})
    )
    .is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext": 0, "d": 2753, "n": 0})).is_err());
    assert!(handle_op("encrypt", &json!({"message": -1, "e": 17, "n": 3233})).is_err());
}

#[test]
fn degenerate_exponent_and_modulus_rejected() {
    // e=0 maps every message to 1 (0^0 included); n=1 collapses everything to 0.
    assert!(handle_op("encrypt", &json!({"message": 65, "e": 0, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": 0, "e": 0, "n": 3233})).is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext": 2790, "d": 0, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": 0, "e": 17, "n": 1})).is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext": 0, "d": 2753, "n": 1})).is_err());
}

#[test]
fn mistyped_and_unknown_rejected() {
    assert!(handle_op("encrypt", &json!({"message": 65.0, "e": 17, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": true, "e": 17, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": "65", "e": 17, "n": 3233})).is_err());
    assert!(handle_op("encrypt", &json!({"message": 65, "e": 17})).is_err());
    assert!(handle_op("decrypt", &json!({"ciphertext": 2790, "n": 3233})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}
