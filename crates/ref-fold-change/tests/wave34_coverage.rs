use ref_fold_change::handle_op;
use serde_json::json;
#[test]
fn exact_valid_preserved() {
    let v = handle_op("series", &json!({"inputs": [2, 2, 2]})).unwrap();
    assert_eq!(v["series"], json!([[2.0, 2.0], [2.0, 1.0], [2.0, 1.0]]));
    let v = handle_op(
        "step",
        &json!({"u": 3, "x": 2, "y": 4, "dt": 0.5, "gain": 2,
                "decay_x": 0.5, "decay_y": 0.25}),
    )
    .unwrap();
    assert_eq!(v, json!({"x": 3.0, "y": 5.0}));
}
#[test]
fn unknown_field_and_unknown_op() {
    for (op, bad) in [
        ("step", json!({"u": 1, "x": 1, "y": 0, "x0": 9})),
        ("step", json!({"u": 1, "x": 1, "y": 0, "gainn": 2})),
        ("series", json!({"inputs": [1], "u": 1})),
        ("step", json!([1, 1, 0])),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
    // Unknown op is not_found even when params would be invalid.
    assert_eq!(
        handle_op("nope", &json!({"dt": -1})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn dt_zero_is_identity_despite_overflow_terms() {
    // ratio overflowed to inf and 0 * inf = NaN rejected the identity step.
    let v = handle_op("step", &json!({"u": 1e308, "x": 1e-308, "y": 5, "dt": 0})).unwrap();
    assert_eq!(v, json!({"x": 1e-308, "y": 5.0}));
    let v = handle_op(
        "series",
        &json!({"inputs": [1e308], "x0": 1e-308, "y0": 5, "dt": 0}),
    )
    .unwrap();
    assert_eq!(v["series"], json!([[1e-308, 5.0]]));
}
#[test]
fn zero_gain_no_nan() {
    // 0 * inf ratio was NaN; a zero gain term is exactly zero.
    let v = handle_op("step", &json!({"u": 1e308, "x": 0, "y": 0, "gain": 0})).unwrap();
    assert_eq!(v, json!({"x": 1e308, "y": 0.0}));
}
#[test]
fn tiny_gain_scaled_ratio() {
    // gain * (u/eps) = 1e-308 * 1e320 = 1e12, but the ratio overflowed first.
    let v = handle_op(
        "step",
        &json!({"u": 1e308, "x": 0, "y": 0, "gain": 1e-308, "decay_x": 0}),
    )
    .unwrap();
    assert_eq!(v["x"], json!(1e308));
    assert!((v["y"].as_f64().unwrap() / 1e12 - 1.0).abs() < 1e-12, "{v}");
    let v = handle_op(
        "step",
        &json!({"u": 1e308, "x": 0, "y": 0, "gain": -1e-308, "decay_x": 0}),
    )
    .unwrap();
    assert_eq!(v["x"], json!(1e308));
    assert!(
        (v["y"].as_f64().unwrap() / -1e12 - 1.0).abs() < 1e-12,
        "{v}"
    );
}
#[test]
fn defaults_and_rejects_preserved() {
    let v = handle_op("series", &json!({"inputs": [1]})).unwrap();
    assert_eq!(v["series"], json!([[1.0, 1.0]]));
    assert!(handle_op("step", &json!({"u": 1, "x": 1, "y": 0, "eps": 0})).is_err());
    assert!(handle_op("step", &json!({"u": 1e308, "x": 1e-308, "y": 0})).is_err());
}
