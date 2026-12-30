use ref_physarum::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
#[test]
fn unknown_stray_nonobject_and_op_code() {
    assert!(handle_op(
        "flux",
        &json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0,"dt":1})
    )
    .is_err());
    assert!(handle_op("update", &json!({"conductance":1,"q":1,"eps":1})).is_err());
    assert!(handle_op(
        "step",
        &json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0,"q":1})
    )
    .is_err());
    assert!(handle_op("flux", &json!([1, 1, 1, 0])).is_err());
    assert_eq!(
        handle_op("bogus", &json!({"conductance":"x"}))
            .unwrap_err()
            .code,
        "not_found"
    );
}
#[test]
fn flux_finite_result_not_lost() {
    let out = handle_op(
        "flux",
        &json!({"conductance":1e308,"edge_length":1e-308,"pressure_a":1e-308,"pressure_b":0}),
    )
    .unwrap();
    assert!(
        (out["flux"].as_f64().unwrap() / 1e12 - 1.0).abs() < 1e-12,
        "{}",
        out["flux"]
    );
    approx(
        handle_op(
            "flux",
            &json!({"conductance":1e-308,"edge_length":1,"pressure_a":1e308,"pressure_b":-1e308}),
        )
        .unwrap()["flux"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    approx(
        handle_op(
            "flux",
            &json!({"conductance":1e308,"edge_length":1e-308,"pressure_a":5,"pressure_b":5}),
        )
        .unwrap()["flux"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op(
            "flux",
            &json!({"conductance":0,"edge_length":1,"pressure_a":1e308,"pressure_b":-1e308}),
        )
        .unwrap()["flux"]
            .as_f64()
            .unwrap(),
        0.0,
    );
}
#[test]
fn update_zero_terms_identity() {
    approx(
        handle_op(
            "update",
            &json!({"conductance":2,"q":1e308,"dt":0,"gain":1e308,"decay":1e308}),
        )
        .unwrap()["conductance"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    approx(
        handle_op(
            "update",
            &json!({"conductance":2,"q":1e308,"dt":1,"gain":0,"decay":0}),
        )
        .unwrap()["conductance"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    approx(
        handle_op(
            "update",
            &json!({"conductance":1e308,"q":0,"dt":1,"gain":0,"decay":0}),
        )
        .unwrap()["conductance"]
            .as_f64()
            .unwrap(),
        1e308,
    );
}
#[test]
fn update_scaled_finite_not_lost() {
    let out = handle_op(
        "update",
        &json!({"conductance":0,"q":1e308,"dt":1e-308,"gain":1e308,"decay":0}),
    )
    .unwrap();
    assert!(
        (out["conductance"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-12,
        "{}",
        out["conductance"]
    );
    // dt*gain overflows alone; scaled term is still 1e308.
    let out = handle_op(
        "update",
        &json!({"conductance":0,"q":1e-308,"dt":1e308,"gain":1e308,"decay":0}),
    )
    .unwrap();
    assert!(
        (out["conductance"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-12,
        "{}",
        out["conductance"]
    );
}
#[test]
fn negative_zero_flux_normalized() {
    let out = handle_op(
        "flux",
        &json!({"conductance":0,"edge_length":1,"pressure_a":0,"pressure_b":10}),
    )
    .unwrap();
    assert!(out["flux"].as_f64().unwrap().is_sign_positive());
}
#[test]
fn exact_step_and_floor() {
    let out = handle_op(
        "step",
        &json!({"conductance":3,"edge_length":2,"pressure_a":9,"pressure_b":1,"dt":0}),
    )
    .unwrap();
    approx(out["flux"].as_f64().unwrap(), 12.0);
    approx(out["conductance"].as_f64().unwrap(), 3.0);
    approx(
        handle_op(
            "update",
            &json!({"conductance":1,"q":0,"dt":100,"gain":0,"decay":1}),
        )
        .unwrap()["conductance"]
            .as_f64()
            .unwrap(),
        0.0,
    );
}
