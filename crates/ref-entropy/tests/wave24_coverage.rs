use ref_entropy::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-12, "{v} vs {want}");
}

#[test]
fn counts_exact() {
    let out = handle_op("entropy", &json!({"observations": ["a", "a", "b", "c"]})).unwrap();
    approx(&out["entropy"], 1.5);
    assert_eq!(out["n"], json!(4));
    assert_eq!(out["n_distinct_or_bins"], json!(3));
    let out = handle_op("entropy", &json!({"observations": [1, 2, 3, 4]})).unwrap();
    approx(&out["entropy"], 2.0);
    let out = handle_op("entropy", &json!({"observations": ["x", "x"]})).unwrap();
    approx(&out["entropy"], 0.0);
    let out = handle_op("entropy", &json!({"observations": []})).unwrap();
    assert_eq!(out["entropy"], json!(0.0), "empty counts preserved");
    assert_eq!(out["n"], json!(0));
}

#[test]
fn distribution_exact_and_reject() {
    let out = handle_op(
        "entropy",
        &json!({"observations": [0.25, 0.75], "is_distribution": true}),
    )
    .unwrap();
    approx(&out["entropy"], 0.8112781244591328);
    let out = handle_op(
        "entropy",
        &json!({"observations": [1, 0], "is_distribution": true}),
    )
    .unwrap();
    approx(&out["entropy"], 0.0);
    for bad in [
        json!({"observations": [0.5, 0.6], "is_distribution": true}),
        json!({"observations": [1.5, -0.5], "is_distribution": true}),
        json!({"observations": [], "is_distribution": true}),
        json!({"observations": ["0.5", 0.5], "is_distribution": true}),
    ] {
        assert!(handle_op("entropy", &bad).is_err(), "{bad}");
    }
}

#[test]
fn numeric_canonical_counting() {
    // Python Counter parity: 1 and 1.0 are the same key.
    let out = handle_op("entropy", &json!({"observations": [1, 1.0, 2]})).unwrap();
    approx(&out["entropy"], 0.9182958340544896);
    assert_eq!(out["n_distinct_or_bins"], json!(2));
    let out = handle_op("entropy", &json!({"observations": [true, 1]})).unwrap();
    approx(&out["entropy"], 0.0);
    assert_eq!(out["n_distinct_or_bins"], json!(1));
    // String "1" stays distinct from number 1.
    let out = handle_op("entropy", &json!({"observations": ["1", 1]})).unwrap();
    approx(&out["entropy"], 1.0);
    assert_eq!(out["n_distinct_or_bins"], json!(2));
}

#[test]
fn is_distribution_mistype_rejected() {
    for bad in [
        json!({"observations": [0.25, 0.75], "is_distribution": "true"}),
        json!({"observations": [0.25, 0.75], "is_distribution": 1}),
    ] {
        assert!(handle_op("entropy", &bad).is_err(), "{bad}");
    }
    // Explicit false = counts mode (preserved).
    let out = handle_op(
        "entropy",
        &json!({"observations": [0.25, 0.75], "is_distribution": false}),
    )
    .unwrap();
    approx(&out["entropy"], 1.0);
}

#[test]
fn observations_bounded() {
    let big: Vec<_> = (0..1_000_001).map(|i| json!(i % 7)).collect();
    assert!(
        handle_op("entropy", &json!({"observations": big})).is_err(),
        "unbounded observations"
    );
    assert!(handle_op("entropy", &json!({"observations": "abc"})).is_err());
    assert!(handle_op("entropy", &json!({})).is_err());
}

#[test]
fn nested_and_null_observations_counted() {
    let out = handle_op("entropy", &json!({"observations": [null, null, [1], [1]]})).unwrap();
    approx(&out["entropy"], 1.0);
    assert_eq!(out["n_distinct_or_bins"], json!(2));
    assert!(handle_op("nope", &json!({"observations": [1]})).is_err());
}
