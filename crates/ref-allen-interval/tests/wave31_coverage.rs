//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_allen_interval::{compose, handle_op, inverse, relate};
use serde_json::json;

#[test]
fn exact_relations_inverse_compose() {
    assert_eq!(relate((5.0, 15.0), (10.0, 20.0)).unwrap(), "overlaps");
    assert_eq!(inverse("overlaps"), Some("overlapped_by"));
    assert_eq!(
        compose("before", "during").unwrap(),
        vec!["before", "meets", "overlaps", "starts", "during"]
    );
    assert_eq!(compose("contains", "contains").unwrap(), vec!["contains"]);
    let o = handle_op("relate", &json!({"a": [0, 10], "b": [10, 20]})).unwrap();
    assert_eq!(o, json!({"relation": "meets", "inverse": "met_by"}));
}

#[test]
fn integer_endpoint_precision_rejected() {
    // 2^53+1 is not exactly representable as f64; rounding would turn
    // this overlaps into meets. Fail closed instead of misrelating.
    assert!(handle_op(
        "relate",
        &json!({"a": [0, 9007199254740993u64], "b": [9007199254740992u64, 9007199254740994u64]})
    )
    .is_err());
    assert!(handle_op(
        "relate",
        &json!({"a": [-9007199254740993i64, 0], "b": [0, 1]})
    )
    .is_err());
    // Exactly 2^53 is representable and still works.
    let o = handle_op(
        "relate",
        &json!({"a": [0, 9007199254740992u64], "b": [9007199254740992u64, 9007199254740994.0]}),
    )
    .unwrap();
    assert_eq!(o["relation"], "meets");
}

#[test]
fn relation_string_bounded_error() {
    let huge = "x".repeat(10_000);
    let e = handle_op("compose", &json!({"first": huge, "second": "before"})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let huge2 = "y".repeat(10_000);
    let e = handle_op("compose", &json!({"first": "before", "second": huge2})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}

#[test]
fn non_object_and_interval_shape() {
    assert!(handle_op("relate", &json!([])).is_err());
    assert!(handle_op("relate", &json!({"a": [0], "b": [1, 2]})).is_err());
    assert!(handle_op("relate", &json!({"a": [0, 1, 2], "b": [1, 2]})).is_err());
    assert!(handle_op("relate", &json!({"a": [true, 1], "b": [1, 2]})).is_err());
    assert!(handle_op("relate", &json!({"a": "x", "b": [1, 2]})).is_err());
}

#[test]
fn subnormal_and_signed_zero() {
    assert_eq!(relate((-0.0, 5e-324), (5e-324, 1.0)).unwrap(), "meets");
    assert_eq!(relate((0.0, 1.0), (-0.0, 2.0)).unwrap(), "starts");
    assert_eq!(relate((-1e308, 1e308), (0.0, 1.0)).unwrap(), "contains");
}

#[test]
fn compose_unknown_and_mistyped() {
    assert!(handle_op("compose", &json!({"first": 1, "second": "before"})).is_err());
    assert!(compose("Before", "before").is_err());
    assert!(compose("", "before").is_err());
    assert_eq!(inverse("bogus"), None);
}
