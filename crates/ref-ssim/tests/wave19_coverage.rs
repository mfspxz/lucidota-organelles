use ref_ssim::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn ssim(x: serde_json::Value, y: serde_json::Value) -> f64 {
    handle_op("ssim", &json!({"x": x, "y": y})).unwrap()["ssim"]
        .as_f64()
        .unwrap()
}

#[test]
fn identical_exact_one() {
    approx(ssim(json!([1, 2, 3]), json!([1, 2, 3])), 1.0);
    approx(ssim(json!([5, 5]), json!([5, 5])), 1.0);
    approx(ssim(json!([0, 0]), json!([0, 0])), 1.0);
    approx(ssim(json!([7]), json!([7])), 1.0);
}

#[test]
fn known_values_exact() {
    let out = handle_op("ssim", &json!({"x": [1, 2, 3], "y": [1, 2, 4]})).unwrap();
    approx(out["ssim"].as_f64().unwrap(), 0.9893996439301496);
    assert_eq!(out["n"], json!(3));
    approx(ssim(json!([10, 20]), json!([20, 10])), 0.07853210163790914);
    approx(ssim(json!([0, 0]), json!([1, 1])), 0.8667110963012329);
}

#[test]
fn defaults_match_explicit_params() {
    let def = ssim(json!([1, 2, 3]), json!([1, 2, 4]));
    let exp = handle_op(
        "ssim",
        &json!({"x": [1, 2, 3], "y": [1, 2, 4],
                "dynamic_range": 255, "k1": 0.01, "k2": 0.03}),
    )
    .unwrap()["ssim"]
        .as_f64()
        .unwrap();
    approx(def, exp);
    let custom = handle_op(
        "ssim",
        &json!({"x": [0, 2], "y": [0, 1], "dynamic_range": 2, "k1": 0.01, "k2": 0.03}),
    )
    .unwrap()["ssim"]
        .as_f64()
        .unwrap();
    approx(custom, 0.6405106970747024);
}

#[test]
fn malformed_samples_rejected() {
    assert!(handle_op("ssim", &json!({"x": [1, 2], "y": [1]})).is_err());
    assert!(handle_op("ssim", &json!({"x": [], "y": []})).is_err());
    assert!(handle_op("ssim", &json!({"x": [1, "a"], "y": [1, 2]})).is_err());
    assert!(handle_op("ssim", &json!({"x": [1, 2]})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn malformed_params_rejected() {
    // Negative range/k are silently squared away; zero constants give 0/0 NaN -> null.
    for bad in [
        json!({"x": [0, 0], "y": [0, 0], "dynamic_range": 0}),
        json!({"x": [1, 2], "y": [1, 2], "dynamic_range": -255}),
        json!({"x": [0, 0], "y": [0, 0], "k1": 0}),
        json!({"x": [1, 2], "y": [1, 2], "k1": -0.01}),
        json!({"x": [0, 0], "y": [0, 0], "k2": 0}),
        json!({"x": [1, 2], "y": [1, 2], "k2": -0.03}),
        json!({"x": [1, 2], "y": [1, 2], "dynamic_range": "255"}),
        json!({"x": [1, 2], "y": [1, 2], "k1": null}),
    ] {
        assert!(handle_op("ssim", &bad).is_err(), "{bad}");
    }
}

#[test]
fn huge_and_tiny_scaled_not_null() {
    approx(ssim(json!([1e308, 1e308]), json!([1e308, 1e308])), 1.0);
    approx(ssim(json!([1e308, -1e308]), json!([1e308, -1e308])), 1.0);
    approx(ssim(json!([1e-308, 1e-308]), json!([1e-308, 1e-308])), 1.0);
    let v = ssim(json!([1e308, 0]), json!([0, 1e308]));
    assert!(v.is_finite() && (-1.0..=1.0).contains(&v), "{v}");
}
