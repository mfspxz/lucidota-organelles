//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_simhash::{distance, fingerprint, handle_op};
use serde_json::json;

#[test]
fn exact_single_token() {
    // sha256("solo") first 8 bytes big-endian
    let o = fingerprint(&[("solo".into(), 1.0)]).unwrap();
    assert_eq!(o["fingerprint"], "5364f2f2fc4f54e9");
    assert_eq!(o["bits_set"], 36);
    assert_eq!(o["total_weight"], 1.0);
    let o = handle_op("fingerprint", &json!({"features": ["alpha"]})).unwrap();
    assert_eq!(o["fingerprint"], "8ed3f6ad685b959e");
}

#[test]
fn mistyped_weight_not_silently_defaulted() {
    for w in [json!("heavy"), json!(true), json!(null), json!([1])] {
        assert!(
            handle_op(
                "fingerprint",
                &json!({"features": [{"token": "x", "weight": w}]})
            )
            .is_err(),
            "weight {w}"
        );
    }
    // absent weight keeps the documented default of 1.0
    let a = handle_op("fingerprint", &json!({"features": [{"token": "x"}]})).unwrap();
    let b = handle_op("fingerprint", &json!({"features": ["x"]})).unwrap();
    assert_eq!(a["fingerprint"], b["fingerprint"]);
}

#[test]
fn features_and_token_bounded() {
    let many: Vec<(String, f64)> = (0..10_001).map(|i| (format!("t{i}"), 1.0)).collect();
    assert!(fingerprint(&many).is_err());
    assert!(fingerprint(&[("x".repeat(257), 1.0)]).is_err());
    assert!(fingerprint(&[("x".repeat(256), 1.0)]).is_ok());
}

#[test]
fn weight_magnitude_bounded() {
    assert!(fingerprint(&[("x".into(), 1e308)]).is_err());
    assert!(fingerprint(&[("x".into(), -1e308)]).is_err());
    assert!(fingerprint(&[("x".into(), 1_000_001.0)]).is_err());
    let o = fingerprint(&[("x".into(), 1_000_000.0)]).unwrap();
    assert_eq!(o["total_weight"], 1_000_000.0);
}

#[test]
fn non_object_and_mistyped_rejected() {
    assert!(handle_op("fingerprint", &json!([1])).is_err());
    assert!(handle_op("distance", &json!("x")).is_err());
    for f in [json!(42), json!(["x"]), json!(null), json!(true)] {
        assert!(
            handle_op("fingerprint", &json!({"features": [f]})).is_err(),
            "feature {f}"
        );
    }
}

#[test]
fn distance_exact() {
    let o = distance(0, u64::MAX);
    assert_eq!(o["hamming"], 64);
    assert_eq!(o["similarity"], 0.0);
    assert_eq!(o["cosine_estimate"], -1.0);
    let o = handle_op(
        "distance",
        &json!({"a": "0123456789ABCDEF", "b": "0123456789abcdef"}),
    )
    .unwrap();
    assert_eq!(o["hamming"], 0);
    assert_eq!(o["cosine_estimate"], 1.0);
}
