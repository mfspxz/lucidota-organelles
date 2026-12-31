// Wave87: 14->20. 1 valid + 5 defect.
use ref_cusum::{cusum, handle_op, manifest, robust_sigma, CusumConfig};
use serde_json::json;
fn fixture(scale: f64) -> Vec<f64> {
    let mut y = vec![0.0; 60];
    y.extend(vec![5.0; 60]);
    y.extend(vec![0.0; 60]);
    for (i, v) in y.iter_mut().enumerate() {
        *v = (*v + ((i * 13) % 5) as f64 * 0.05) * scale;
    }
    y
}
#[test]
fn valid_semantics_preserved() {
    let out = handle_op("cusum", &json!({"series":fixture(1.0)})).unwrap();
    assert!(!out["alarms"].as_array().unwrap().is_empty());
    assert!(cusum(&vec![2.0; 200], &CusumConfig::default()).is_empty());
}
#[test]
fn defect_manifest_schema_closed_optionals_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    let s = &m["contracts"][0]["input_schema"];
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert_eq!(s["required"], json!(["series"]));
    for k in ["k_sigma", "h_sigma"] {
        assert_eq!(s["properties"][k]["type"], json!("number"), "{s}");
    }
    for k in ["min_gap", "rebaseline_window"] {
        assert_eq!(s["properties"][k]["type"], json!("integer"), "{s}");
    }
    assert_eq!(s["properties"]["series"]["maxItems"], json!(100000));
}
#[test]
fn defect_unknown_field_and_op_echo_bounded() {
    let huge = "x".repeat(100_000);
    let mut obj = serde_json::Map::new();
    obj.insert("series".into(), json!([1.0, 2.0]));
    obj.insert(huge.clone(), json!(1));
    let e = handle_op("cusum", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
}
#[test]
fn defect_mistyped_config_not_masked_by_bad_series() {
    let e = handle_op("cusum", &json!({"series":["x"],"k_sigma":"bad"})).unwrap_err();
    assert!(e.message.contains("k_sigma"), "{}", e.message);
    let e = handle_op("cusum", &json!({"series":"bad","min_gap":-1})).unwrap_err();
    assert!(e.message.contains("min_gap"), "{}", e.message);
}
#[test]
fn defect_scale_invariance_tiny_series() {
    // Absolute 1e-12 sigma floor swallows a 1e-13-scale step entirely.
    let base: Vec<(usize, i8)> = cusum(&fixture(1.0), &CusumConfig::default())
        .iter()
        .map(|a| (a.index, a.direction))
        .collect();
    assert!(!base.is_empty());
    let tiny: Vec<(usize, i8)> = cusum(&fixture(1e-13), &CusumConfig::default())
        .iter()
        .map(|a| (a.index, a.direction))
        .collect();
    assert_eq!(tiny, base);
}
#[test]
fn defect_robust_sigma_overflow_finite() {
    let s = robust_sigma(&[-1.7e308, 1.7e308]);
    assert!(s.is_finite() && s > 0.0, "sigma {s}");
    let s = robust_sigma(&[0.0, 1e308, 0.0, 1e308, 0.0]);
    assert!(s.is_finite() && s > 0.0, "sigma {s}");
}
