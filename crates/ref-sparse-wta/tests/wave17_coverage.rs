use ref_sparse_wta::handle_op;
use serde_json::json;

#[test]
fn expand_exact() {
    // sha256("s:i:r") bucket/sign per round, computed independently:
    // i=0,v=2 -> (3,-),(7,-),(6,+); i=1,v=-1 -> (1,-),(3,-),(0,-).
    let out = handle_op("expand", &json!({"values": [2, -1], "m": 8, "salt": "s"})).unwrap();
    assert_eq!(out["m"], json!(8));
    assert_eq!(
        out["vector"],
        json!([1.0, 1.0, 0.0, -1.0, 0.0, 0.0, 2.0, -2.0])
    );
    let empty = handle_op("expand", &json!({"values": [], "m": 3})).unwrap();
    assert_eq!(empty["vector"], json!([0.0, 0.0, 0.0]));
}

#[test]
fn top_k_exact() {
    let out = handle_op("top_k_mask", &json!({"values": [3, 1, 3, 2], "k": 2})).unwrap();
    assert_eq!(out["mask"], json!([1, 0, 1, 0]));
    let none = handle_op("top_k_mask", &json!({"values": [3, 1], "k": 0})).unwrap();
    assert_eq!(none["mask"], json!([0, 0]));
    // k beyond the vector length selects everything.
    let all = handle_op("top_k_mask", &json!({"values": [3, 1], "k": 99})).unwrap();
    assert_eq!(all["mask"], json!([1, 1]));
}

#[test]
fn hamming_exact() {
    let out = handle_op("hamming", &json!({"a": [1, 0, 1, 1], "b": [1, 1, 0, 1]})).unwrap();
    assert_eq!(out["hamming"], json!(2));
    // Numerically equal values are equal even when one side is
    // written as a float.
    let eq = handle_op("hamming", &json!({"a": [1, 2], "b": [1.0, 2.0]})).unwrap();
    assert_eq!(eq["hamming"], json!(0));
}

#[test]
fn malformed_salt_and_m_rejected() {
    assert!(handle_op("expand", &json!({"values": [1], "m": 4, "salt": 42})).is_err());
    assert!(handle_op("expand", &json!({"values": [1], "m": 0})).is_err());
    assert!(handle_op("expand", &json!({"values": [1], "m": 2.5})).is_err());
    assert!(handle_op("expand", &json!({"values": [1], "m": -4})).is_err());
}

#[test]
fn malformed_k_and_hamming_rejected() {
    assert!(handle_op("top_k_mask", &json!({"values": [1], "k": -1})).is_err());
    assert!(handle_op("top_k_mask", &json!({"values": [1], "k": 0.5})).is_err());
    assert!(handle_op("hamming", &json!({"a": ["x"], "b": ["x"]})).is_err());
    assert!(handle_op("hamming", &json!({"a": [true], "b": [1]})).is_err());
    assert!(handle_op("hamming", &json!({"a": [1, 2], "b": [1]})).is_err());
}

#[test]
fn overflow_rejected() {
    // m=1, salt "": all three rounds land in bucket 0 with sign -,
    // so the sum is -3e308 = -inf, which must not become JSON null.
    assert!(handle_op("expand", &json!({"values": [1e308], "m": 1})).is_err());
}
