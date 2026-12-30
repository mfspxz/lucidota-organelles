use ref_perceptual_dedupe::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_rejected() {
    // Typo'd max_distance must not silently default to 4.
    assert!(handle_op("cluster", &json!({"hashes": {"a": 0}, "max_distanc": 0})).is_err());
    assert!(handle_op("dhash", &json!({"values": [2, 1], "bits": 1})).is_err());
    assert!(handle_op("phash", &json!({"values": [1], "max_distance": 1})).is_err());
    assert!(handle_op("hamming", &json!({"a": 1, "b": 2, "c": 3})).is_err());
    assert!(handle_op("dhash", &json!([2, 1])).is_err());
}

#[test]
fn caps_enforced() {
    let values: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op("dhash", &json!({"values": values})).is_err());
    let mut hashes = serde_json::Map::new();
    for i in 0..100_001 {
        hashes.insert(format!("h{i}"), json!(i));
    }
    assert!(handle_op("cluster", &json!({"hashes": hashes})).is_err());
}

#[test]
fn phash_subnormal_mean_exact() {
    // True mean of [5e-324, 0] is positive: bits 10 = 2, not 11.
    let out = handle_op("phash", &json!({"values": [5e-324, 0]})).unwrap();
    assert_eq!(out["hash"], json!(2));
    // Cancellation: true mean of [1e308, 0.1, -1e308] is 1/30 > 0,
    // so bits are 110 = 6.
    let out = handle_op("phash", &json!({"values": [1e308, 0.1, -1e308]})).unwrap();
    assert_eq!(out["hash"], json!(6));
}

#[test]
fn dhash_long_exact_preserved() {
    // 200 descending values -> 199 one-bits = 2^199 - 1.
    let values: Vec<i64> = (1..=200).rev().collect();
    let out = handle_op("dhash", &json!({"values": values})).unwrap();
    assert_eq!(
        out["hash"],
        json!("803469022129495137770981046170581301261101496891396417650687")
    );
    assert_eq!(out["bits"], json!(199));
}

#[test]
fn whitespace_hash_name_rejected() {
    assert!(handle_op("cluster", &json!({"hashes": {"  ": 0}})).is_err());
}

#[test]
fn defaults_preserved() {
    let out = handle_op("cluster", &json!({"hashes": {"a": 0, "b": 15}})).unwrap();
    assert_eq!(out["clusters"], json!([["a", "b"]]));
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
