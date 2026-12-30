use ref_entropy::handle_op;
use serde_json::json;
fn approx(v: &serde_json::Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-12, "{v} vs {want}");
}
#[test]
fn exact_valid_preserved() {
    let out = handle_op("entropy", &json!({"observations": ["a", "a", "b", "c"]})).unwrap();
    approx(&out["entropy"], 1.5);
    let out = handle_op(
        "entropy",
        &json!({"observations": [0.25, 0.75], "is_distribution": true}),
    )
    .unwrap();
    approx(&out["entropy"], 0.8112781244591328);
    let out = handle_op("entropy", &json!({"observations": []})).unwrap();
    assert_eq!(out["entropy"], json!(0.0));
    // Degenerate distribution: entropy is +0.0, never -0.0.
    let out = handle_op(
        "entropy",
        &json!({"observations": [1, 0], "is_distribution": true}),
    )
    .unwrap();
    assert!(out["entropy"].as_f64().unwrap().is_sign_positive());
}
#[test]
fn unknown_field_rejected() {
    // A typo'd optional silently fell back to counts mode; base was ignored.
    for bad in [
        json!({"observations": [0.25, 0.75], "is_distributoin": true}),
        json!({"observations": [1, 2], "base": "nats"}),
        json!([1, 2]),
        json!("x"),
    ] {
        assert!(handle_op("entropy", &bad).is_err(), "{bad}");
    }
}
#[test]
fn distribution_within_tolerance_normalized() {
    // Sum 1.0000005 is inside the 1e-6 tolerance but gave negative entropy.
    let out = handle_op(
        "entropy",
        &json!({"observations": [1.0000005, 0], "is_distribution": true}),
    )
    .unwrap();
    approx(&out["entropy"], 0.0);
    assert!(out["entropy"].as_f64().unwrap() >= 0.0);
    let out = handle_op(
        "entropy",
        &json!({"observations": [0.50000045, 0.50000045], "is_distribution": true}),
    )
    .unwrap();
    assert!(
        (out["entropy"].as_f64().unwrap() - 1.0).abs() < 1e-9,
        "{out}"
    );
}
#[test]
fn large_integral_float_counts_as_same_value() {
    // Python Counter parity: 1e19 == 10000000000000000000.
    let out = handle_op(
        "entropy",
        &json!({"observations": [10000000000000000000u64, 1e19]}),
    )
    .unwrap();
    approx(&out["entropy"], 0.0);
    assert_eq!(out["n_distinct_or_bins"], json!(1));
}
#[test]
fn distribution_tolerance_boundary_preserved() {
    assert!(handle_op(
        "entropy",
        &json!({"observations": [0.5, 0.5000005], "is_distribution": true})
    )
    .is_ok());
    assert!(handle_op(
        "entropy",
        &json!({"observations": [0.5, 0.500002], "is_distribution": true})
    )
    .is_err());
    assert!(handle_op(
        "entropy",
        &json!({"observations": [2], "is_distribution": true})
    )
    .is_err());
}
#[test]
fn unknown_op_and_canonical_counts_preserved() {
    assert_eq!(
        handle_op("nope", &json!({"observations": [1]}))
            .unwrap_err()
            .code,
        "not_found"
    );
    let out = handle_op("entropy", &json!({"observations": [-0.0, 0, false]})).unwrap();
    approx(&out["entropy"], 0.0);
    assert_eq!(out["n_distinct_or_bins"], json!(1));
}
