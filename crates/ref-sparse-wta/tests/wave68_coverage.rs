//! Wave68: closed schemas, exact values, salt cap, m-range ordering.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_sparse_wta::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op("expand", &json!({"values":[2,-1],"m":8,"salt":"s"})).unwrap();
    assert_eq!(
        out["vector"],
        json!([1.0, 1.0, 0.0, -1.0, 0.0, 0.0, 2.0, -2.0])
    );
    let empty = handle_op("expand", &json!({"values":[],"m":3})).unwrap();
    assert_eq!(empty["vector"], json!([0.0, 0.0, 0.0]));
    assert_eq!(
        handle_op("top_k_mask", &json!({"values":[3,1,3,2],"k":2})).unwrap()["mask"],
        json!([1, 0, 1, 0])
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":[1,0,1],"b":[1,1,0]})).unwrap()["hamming"],
        json!(2)
    );
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let expand = &manifest().contracts[0].input_schema;
    assert_eq!(expand["properties"]["values"]["maxItems"], 1000000);
    assert_eq!(expand["properties"]["m"]["maximum"], 10000000);
    assert!(expand["properties"].get("salt").is_some());
    let topk = &manifest().contracts[1].input_schema;
    assert_eq!(topk["properties"]["values"]["maxItems"], 1000000);
    assert!(topk["properties"].get("k").is_some());
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("expand", &json!({"values":[big],"m":4})).is_err());
    assert!(handle_op("top_k_mask", &json!({"values":[big,1],"k":1})).is_err());
    assert!(handle_op("expand", &json!({"values":[-9007199254740993i64],"m":4})).is_err());
}
#[test]
fn oversized_salt_rejected() {
    // Salt is re-hashed per value per round; unbounded length is a
    // work multiplier, not just a string.
    let salt = "s".repeat(4097);
    assert!(handle_op("expand", &json!({"values":[1],"m":4,"salt":salt})).is_err());
}
#[test]
fn m_range_error_not_masked_by_values() {
    let e = handle_op("expand", &json!({"values":"x","m":0})).unwrap_err();
    assert!(e.message.contains("m out of range"), "{}", e.message);
    let e = handle_op("expand", &json!({"values":"x","m":10000001})).unwrap_err();
    assert!(e.message.contains("m out of range"), "{}", e.message);
}
#[test]
fn guard_hamming_exact_and_salt_at_cap() {
    // Hamming keeps exact large-integer comparison (not f64 collapse).
    let big = 9007199254740993u64;
    assert_eq!(
        handle_op("hamming", &json!({"a":[big],"b":[9007199254740992u64]})).unwrap()["hamming"],
        json!(1)
    );
    let salt = "s".repeat(4096);
    assert!(handle_op("expand", &json!({"values":[1],"m":4,"salt":salt})).is_ok());
    assert!(handle_op("expand", &json!({"values":[1],"m":2.5})).is_err());
}
