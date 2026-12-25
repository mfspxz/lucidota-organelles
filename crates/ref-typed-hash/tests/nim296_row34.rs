//! NIM-296 row 34 (C1+C2): typed hash seal determinism/refusals.
use ref_typed_hash::seal_value;
#[test]
fn c1_r034_seal_deterministic_key_order_invariant() {
    let a = seal_value(&serde_json::json!({"b":1,"a":"x"})).unwrap();
    let b = seal_value(&serde_json::json!({"a":"x","b":1})).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 64);
    assert_ne!(a, seal_value(&serde_json::json!({"a":"y","b":1})).unwrap());
}
#[test]
fn c2_r034_float_and_big_u64_refused_not_hashed() {
    assert!(seal_value(&serde_json::json!(1.5)).is_err());
    assert!(seal_value(&serde_json::json!(u64::MAX)).is_err());
    assert!(seal_value(&serde_json::json!({"nested":[1.0]})).is_err());
}
