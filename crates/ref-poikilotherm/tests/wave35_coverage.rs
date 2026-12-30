use ref_poikilotherm::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
#[test]
fn unknown_stray_nonobject_and_op_code() {
    assert!(handle_op("activity", &json!({"temp_c":25,"t_low":283.15})).is_err());
    assert!(handle_op("rate", &json!({"temp_k":298.15,"low_c":5})).is_err());
    assert!(handle_op("c_to_k", &json!({"celsius":25,"rho_25":1})).is_err());
    assert!(handle_op("rate", &json!([298.15])).is_err());
    assert_eq!(
        handle_op("bogus", &json!({"temp_k":"x"})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn rho_zero_and_tiny_overflow_exponent() {
    approx(
        handle_op(
            "rate",
            &json!({"temp_k":400,"rho_25":0,"delta_h_activation":1e308}),
        )
        .unwrap()["rate"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    let v = handle_op(
        "rate",
        &json!({"temp_k":400,"rho_25":1e-308,"delta_h_activation":2e6}),
    )
    .unwrap()["rate"]
        .as_f64()
        .unwrap();
    assert!((v / 5.1538137026504794e+54 - 1.0).abs() < 1e-9, "{v}");
}
#[test]
fn activity_absolute_zero_low_endpoint() {
    let out = handle_op(
        "activity",
        &json!({"temp_c":25,"low_c":-273.15,"high_c":40}),
    )
    .unwrap();
    approx(out["rate"].as_f64().unwrap(), 0.9948086999304289);
    approx(out["max_rate"].as_f64().unwrap(), 1.6931214547718185);
    approx(out["activity"].as_f64().unwrap(), 0.5875589711102556);
}
#[test]
fn activity_huge_high_interpolation() {
    let out = handle_op(
        "activity",
        &json!({"temp_c":25,"low_c":5,"high_c":1e308,"samples":2,"rho_25":1e-308}),
    )
    .unwrap();
    let mx = out["max_rate"].as_f64().unwrap();
    assert!((mx / 1050752.5280485246 - 1.0).abs() < 1e-9, "{mx}");
    let act = out["activity"].as_f64().unwrap();
    assert!((0.0..1e-300).contains(&act), "{act}");
}
#[test]
fn exact_scaling_and_limits() {
    let a = handle_op("rate", &json!({"temp_k":298.15})).unwrap()["rate"]
        .as_f64()
        .unwrap();
    let b = handle_op("rate", &json!({"temp_k":298.15,"rho_25":2})).unwrap()["rate"]
        .as_f64()
        .unwrap();
    approx(b, 2.0 * a);
    approx(
        handle_op("rate", &json!({"temp_k":400,"delta_h_high":1e308})).unwrap()["rate"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op("rate", &json!({"temp_k":400,"delta_h_activation":-1e308})).unwrap()["rate"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op("c_to_k", &json!({"celsius":-273.15})).unwrap()["kelvin"]
            .as_f64()
            .unwrap(),
        0.0,
    );
}
#[test]
fn activity_temp_outside_range_clamped() {
    let out = handle_op(
        "activity",
        &json!({"temp_c":25,"low_c":25,"high_c":26,"samples":2}),
    )
    .unwrap();
    let act = out["activity"].as_f64().unwrap();
    assert!(act > 0.0 && act <= 1.0, "{act}");
    assert!(handle_op("activity", &json!({"temp_c":-300})).is_err());
}
