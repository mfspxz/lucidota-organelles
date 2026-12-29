use ref_honeybee::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn update_known_values_exact() {
    let out = handle_op(
        "update",
        &json!({"store": 10, "inflow": [2, 3], "outflow": [1],
                "alpha": 2, "beta": 3, "dt": 0.5, "base": 1, "gain": 0.5, "limit": 10}),
    )
    .unwrap();
    approx(out["delta"].as_f64().unwrap(), 7.0);
    approx(out["store"].as_f64().unwrap(), 13.5);
    approx(out["dance_duration"].as_f64().unwrap(), 4.5);
}

#[test]
fn defaults_and_store_floor() {
    let out = handle_op("update", &json!({"store": 1, "inflow": [], "outflow": [5]})).unwrap();
    approx(out["delta"].as_f64().unwrap(), -5.0);
    approx(out["store"].as_f64().unwrap(), 0.0);
    // dance = clamp(1 + 1*(-5), 0, 10) = 0
    approx(out["dance_duration"].as_f64().unwrap(), 0.0);
    let out = handle_op(
        "update",
        &json!({"store": 2, "inflow": [3], "outflow": [], "dt": 0}),
    )
    .unwrap();
    approx(out["store"].as_f64().unwrap(), 2.0);
    approx(out["dance_duration"].as_f64().unwrap(), 4.0);
}

#[test]
fn dance_known_values_and_saturation() {
    let d = |v: serde_json::Value| {
        handle_op("dance", &v).unwrap()["dance_duration"]
            .as_f64()
            .unwrap()
    };
    approx(
        d(json!({"delta_store": 7, "base": 1, "gain": 0.5, "limit": 10})),
        4.5,
    );
    approx(d(json!({"delta_store": 100})), 10.0);
    approx(d(json!({"delta_store": -100})), 0.0);
    approx(d(json!({"delta_store": 0, "limit": 0})), 0.0);
    // gain*delta overflow saturates to limit, it is not null.
    approx(
        d(json!({"delta_store": 1e308, "base": 1, "gain": 1e308, "limit": 10})),
        10.0,
    );
}

#[test]
fn malformed_rejected() {
    for bad in [
        json!({"inflow": [1], "outflow": []}),
        json!({"store": 1, "outflow": []}),
        json!({"store": 1, "inflow": [1]}),
        json!({"store": "1", "inflow": [1], "outflow": []}),
        json!({"store": 1, "inflow": [1, "a"], "outflow": []}),
        json!({"store": 1, "inflow": [true], "outflow": []}),
        json!({"store": 1, "inflow": 1, "outflow": []}),
        json!({"store": 1, "inflow": [1], "outflow": [], "alpha": "2"}),
        json!({"store": 1, "inflow": [1], "outflow": [], "dt": null}),
    ] {
        assert!(handle_op("update", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("dance", &json!({})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn negative_params_rejected_no_clamp_panic() {
    // limit<0 panics f64::clamp(0.0, limit); negative store/flows/rates
    // invert the common-store semantics.
    for bad in [
        json!({"store": -1, "inflow": [1], "outflow": []}),
        json!({"store": 1, "inflow": [-1], "outflow": []}),
        json!({"store": 1, "inflow": [], "outflow": [-1]}),
        json!({"store": 1, "inflow": [1], "outflow": [], "alpha": -1}),
        json!({"store": 1, "inflow": [1], "outflow": [], "beta": -1}),
        json!({"store": 1, "inflow": [1], "outflow": [], "dt": -1}),
        json!({"store": 1, "inflow": [1], "outflow": [], "base": -1}),
        json!({"store": 1, "inflow": [1], "outflow": [], "gain": -1}),
        json!({"store": 1, "inflow": [1], "outflow": [], "limit": -1}),
    ] {
        assert!(handle_op("update", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"delta_store": 1, "limit": -10}),
        json!({"delta_store": 1, "base": -1}),
        json!({"delta_store": 1, "gain": -1}),
    ] {
        assert!(handle_op("dance", &bad).is_err(), "{bad}");
    }
}

#[test]
fn overflow_rejected_not_null() {
    for bad in [
        json!({"store": 1, "inflow": [1e308, 1e308], "outflow": []}),
        json!({"store": 1, "inflow": [1e308], "outflow": [], "alpha": 1e308}),
        json!({"store": 1e308, "inflow": [1e308], "outflow": [], "dt": 1e308}),
        json!({"store": 1, "inflow": [], "outflow": [1e308, 1e308]}),
    ] {
        assert!(handle_op("update", &bad).is_err(), "{bad}");
    }
}
