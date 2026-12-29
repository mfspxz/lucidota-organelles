use ref_poikilotherm::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn c_to_k_exact() {
    let out = handle_op("c_to_k", &json!({"celsius": 25})).unwrap();
    approx(out["kelvin"].as_f64().unwrap(), 298.15);
    let zero = handle_op("c_to_k", &json!({"celsius": -273.15})).unwrap();
    approx(zero["kelvin"].as_f64().unwrap(), 0.0);
}

#[test]
fn rate_exact() {
    // Schoolfield defaults at 298.15 K and 310 K, computed
    // independently from the published equation.
    let out = handle_op("rate", &json!({"temp_k": 298.15})).unwrap();
    approx(out["rate"].as_f64().unwrap(), 0.9451441438418893);
    let hot = handle_op("rate", &json!({"temp_k": 310})).unwrap();
    approx(hot["rate"].as_f64().unwrap(), 0.6156605736089665);
    let zero_rho = handle_op("rate", &json!({"temp_k": 298.15, "rho_25": 0})).unwrap();
    approx(zero_rho["rate"].as_f64().unwrap(), 0.0);
}

#[test]
fn activity_exact() {
    // Activity re-anchors t_low/t_high to low_c/high_c (5/40 C), so
    // its rate differs from the default-parameter rate above.
    let out = handle_op("activity", &json!({"temp_c": 25})).unwrap();
    approx(out["rate"].as_f64().unwrap(), 0.9906241730635559);
    approx(out["max_rate"].as_f64().unwrap(), 1.6937395932690664);
    approx(out["activity"].as_f64().unwrap(), 0.5848739540601776);
}

#[test]
fn malformed_temperatures_rejected() {
    assert!(handle_op("c_to_k", &json!({"celsius": -300})).is_err());
    assert!(handle_op("rate", &json!({"temp_k": 0})).is_err());
    assert!(handle_op("rate", &json!({"temp_k": -5})).is_err());
    assert!(handle_op("rate", &json!({"temp_k": 298.15, "t_low": 0})).is_err());
    assert!(handle_op(
        "rate",
        &json!({"temp_k": 298.15, "t_low": 310, "t_high": 300})
    )
    .is_err());
    assert!(handle_op("activity", &json!({"temp_c": 25, "low_c": 40, "high_c": 5})).is_err());
    assert!(handle_op("activity", &json!({"temp_c": 25, "low_c": -300})).is_err());
}

#[test]
fn malformed_parameters_rejected() {
    assert!(handle_op("rate", &json!({"temp_k": 298.15, "r_cal": 0})).is_err());
    assert!(handle_op("rate", &json!({"temp_k": 298.15, "r_cal": -1.987})).is_err());
    assert!(handle_op("rate", &json!({"temp_k": 298.15, "rho_25": -1})).is_err());
    // exp() overflow must not surface as a JSON null rate.
    assert!(handle_op("rate", &json!({"temp_k": 400, "delta_h_activation": 1e308})).is_err());
}

#[test]
fn malformed_samples_rejected() {
    for samples in [
        json!("141"),
        json!(1),
        json!(0),
        json!(-5),
        json!(2.5),
        json!(2_000_000),
    ] {
        assert!(
            handle_op("activity", &json!({"temp_c": 25, "samples": samples})).is_err(),
            "samples {samples}"
        );
    }
}
