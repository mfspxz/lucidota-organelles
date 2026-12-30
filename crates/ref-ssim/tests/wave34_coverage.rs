use ref_ssim::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn val(v: serde_json::Value) -> f64 {
    handle_op("ssim", &v).unwrap()["ssim"].as_f64().unwrap()
}
#[test]
fn exact_valid_preserved() {
    approx(
        val(json!({"x": [1, 2, 3], "y": [1, 2, 4]})),
        0.9893996439301496,
    );
    approx(val(json!({"x": [5, 5], "y": [5, 5]})), 1.0);
    approx(val(json!({"x": [0, 0], "y": [1, 1]})), 0.8667110963012329);
}
#[test]
fn unknown_field_rejected() {
    for bad in [
        json!({"x": [1, 2], "y": [1, 2], "dynamic_rang": 2}),
        json!({"x": [1, 2], "y": [1, 2], "k3": 0.01}),
        json!([[1, 2], [1, 2]]),
    ] {
        assert!(handle_op("ssim", &bad).is_err(), "{bad}");
    }
}
#[test]
fn huge_constants_saturate_not_nan() {
    // c1 overflowed to inf, inf/inf = NaN, valid input rejected.
    approx(val(json!({"x": [0, 0], "y": [1, 1], "k1": 1e308})), 1.0);
    // k2 huge: contrast factor -> 1, luminance factor remains exact.
    approx(
        val(json!({"x": [0, 2], "y": [0, 1], "dynamic_range": 2, "k2": 1e308})),
        0.8000639795265515,
    );
    // k1*dynamic_range overflowed before the /s scaling could cancel it.
    approx(
        val(json!({"x": [0, 0], "y": [0, 0], "dynamic_range": 1e308, "k1": 1e308})),
        1.0,
    );
}
#[test]
fn samples_bounded() {
    let big = vec![1.0; 1_000_001];
    assert!(handle_op("ssim", &json!({"x": big, "y": vec![1.0; 1_000_001]})).is_err());
}
#[test]
fn range_and_extremes_preserved() {
    approx(
        val(json!({"x": [1e308, -1e308], "y": [1e308, -1e308]})),
        1.0,
    );
    let v = val(json!({"x": [0, 2], "y": [2, 0], "dynamic_range": 2,
                       "k1": 1e-308, "k2": 1e-308}));
    assert!((-1.0..=1.0).contains(&v), "{v}");
    approx(v, -1.0);
}
#[test]
fn defaults_and_rejects_preserved() {
    let def = val(json!({"x": [1, 2, 3], "y": [1, 2, 4]}));
    let exp = val(json!({"x": [1, 2, 3], "y": [1, 2, 4],
                         "dynamic_range": 255, "k1": 0.01, "k2": 0.03}));
    approx(def, exp);
    assert!(handle_op("ssim", &json!({"x": [1], "y": [1], "k1": 0})).is_err());
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
}
