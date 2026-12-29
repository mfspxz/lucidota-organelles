use ref_physarum::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn flux(c: f64, len: f64, pa: f64, pb: f64) -> f64 {
    handle_op(
        "flux",
        &json!({"conductance": c, "edge_length": len, "pressure_a": pa, "pressure_b": pb}),
    )
    .unwrap()["flux"]
        .as_f64()
        .unwrap()
}

#[test]
fn flux_exact() {
    approx(flux(2.0, 4.0, 10.0, 6.0), 2.0);
    approx(flux(2.0, 4.0, 6.0, 10.0), -2.0);
    approx(flux(2.0, 4.0, 7.0, 7.0), 0.0);
    approx(flux(0.0, 4.0, 10.0, 6.0), 0.0);
    // eps floors the length: 2 / max(0.5, 1) * 3 = 6
    let out = handle_op(
        "flux",
        &json!({"conductance": 2, "edge_length": 0.5, "pressure_a": 3,
                "pressure_b": 0, "eps": 1}),
    )
    .unwrap();
    approx(out["flux"].as_f64().unwrap(), 6.0);
}

#[test]
fn update_exact_and_defaults() {
    let out = handle_op(
        "update",
        &json!({"conductance": 2, "q": 2, "dt": 0.5, "gain": 1, "decay": 0.05}),
    )
    .unwrap();
    approx(out["conductance"].as_f64().unwrap(), 2.95);
    // |q|: sign of flux does not matter
    let neg = handle_op(
        "update",
        &json!({"conductance": 2, "q": -2, "dt": 0.5, "gain": 1, "decay": 0.05}),
    )
    .unwrap();
    approx(neg["conductance"].as_f64().unwrap(), 2.95);
    // defaults dt=1 gain=1 decay=0.05: 2 + (2 - 0.1) = 3.9
    let def = handle_op("update", &json!({"conductance": 2, "q": 2})).unwrap();
    approx(def["conductance"].as_f64().unwrap(), 3.9);
    // decay floors at zero, never negative conductance
    let floor = handle_op(
        "update",
        &json!({"conductance": 1, "q": 0, "dt": 10, "gain": 1, "decay": 1}),
    )
    .unwrap();
    approx(floor["conductance"].as_f64().unwrap(), 0.0);
}

#[test]
fn step_exact_composition() {
    let out = handle_op(
        "step",
        &json!({"conductance": 2, "edge_length": 4, "pressure_a": 10,
                "pressure_b": 6, "dt": 0.5}),
    )
    .unwrap();
    approx(out["flux"].as_f64().unwrap(), 2.0);
    approx(out["conductance"].as_f64().unwrap(), 2.95);
    let def = handle_op(
        "step",
        &json!({"conductance": 2, "edge_length": 4, "pressure_a": 10, "pressure_b": 6}),
    )
    .unwrap();
    approx(def["conductance"].as_f64().unwrap(), 3.9);
}

#[test]
fn malformed_params_rejected() {
    // Negative conductance / gain and non-positive eps are not physical inputs;
    // silently using them (or ignoring eps<=0 via max) is a wrong value.
    assert!(handle_op(
        "flux",
        &json!({"conductance": -1, "edge_length": 4, "pressure_a": 10, "pressure_b": 6})
    )
    .is_err());
    assert!(handle_op(
        "flux",
        &json!({"conductance": 1, "edge_length": 0, "pressure_a": 10, "pressure_b": 6})
    )
    .is_err());
    assert!(handle_op(
        "flux",
        &json!({"conductance": 1, "edge_length": -4, "pressure_a": 10, "pressure_b": 6})
    )
    .is_err());
    for eps in [json!(0), json!(-1e-12)] {
        assert!(handle_op(
            "flux",
            &json!({"conductance": 1, "edge_length": 4, "pressure_a": 10,
                    "pressure_b": 6, "eps": eps})
        )
        .is_err());
    }
    assert!(handle_op("update", &json!({"conductance": -1, "q": 1})).is_err());
    assert!(handle_op("update", &json!({"conductance": 1, "q": 1, "gain": -1})).is_err());
    assert!(handle_op("update", &json!({"conductance": 1, "q": 1, "dt": -1})).is_err());
    assert!(handle_op("update", &json!({"conductance": 1, "q": 1, "decay": -1})).is_err());
}

#[test]
fn overflow_rejected_not_null() {
    assert!(handle_op(
        "flux",
        &json!({"conductance": 1e308, "edge_length": 1e-308,
                "pressure_a": 1, "pressure_b": 0})
    )
    .is_err());
    assert!(handle_op(
        "flux",
        &json!({"conductance": 1, "edge_length": 1,
                "pressure_a": 1e308, "pressure_b": -1e308})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"conductance": 1e308, "q": 1e308, "dt": 10, "gain": 10, "decay": 0})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"conductance": 1e308, "edge_length": 1e-308,
                "pressure_a": 1, "pressure_b": 0})
    )
    .is_err());
}

#[test]
fn mistyped_and_missing_rejected() {
    assert!(handle_op(
        "flux",
        &json!({"conductance": "2", "edge_length": 4, "pressure_a": 10, "pressure_b": 6})
    )
    .is_err());
    assert!(handle_op(
        "flux",
        &json!({"conductance": 2, "edge_length": 4, "pressure_a": 10})
    )
    .is_err());
    assert!(handle_op(
        "flux",
        &json!({"conductance": 2, "edge_length": 4, "pressure_a": 10,
                "pressure_b": 6, "eps": "x"})
    )
    .is_err());
    assert!(handle_op("update", &json!({"conductance": 1, "q": 1, "dt": null})).is_err());
    assert!(handle_op("update", &json!({"conductance": 1})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}
