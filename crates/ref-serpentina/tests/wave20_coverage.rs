use ref_serpentina::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn assess(v: serde_json::Value) -> serde_json::Value {
    handle_op("assess", &v).unwrap()
}

#[test]
fn known_values_exact() {
    let out = assess(json!({"length": 2, "width": 1, "height": 0.5, "mass": 8}));
    approx(out["sphericity_index"].as_f64().unwrap(), 0.5);
    approx(out["flatness_index"].as_f64().unwrap(), 3.0);
    approx(
        out["righting_time_index"].as_f64().unwrap(),
        5.715302236126327,
    );
    approx(
        out["recovery_priority"].as_f64().unwrap(),
        0.5715302236126327,
    );
}

#[test]
fn defaults_match_explicit_and_priority_saturates() {
    let def = assess(json!({"length": 2, "width": 1, "height": 0.5, "mass": 8}));
    let exp = assess(json!({"length": 2, "width": 1, "height": 0.5, "mass": 8,
        "b": 1.0/3.0, "k": 0.35, "neck_lever": 1, "max_index": 10}));
    assert_eq!(def, exp);
    // Cube, b/k zeroed: righting = 1/lever; priority clamps at 1.
    let out = assess(json!({"length": 3, "width": 3, "height": 3, "mass": 27,
        "b": 0, "k": 0, "neck_lever": 0.5, "max_index": 1}));
    approx(out["sphericity_index"].as_f64().unwrap(), 1.0);
    approx(out["flatness_index"].as_f64().unwrap(), 1.0);
    approx(out["righting_time_index"].as_f64().unwrap(), 2.0);
    approx(out["recovery_priority"].as_f64().unwrap(), 1.0);
}

#[test]
fn malformed_dimensions_rejected() {
    for bad in [
        json!({"length": 0, "width": 1, "height": 1, "mass": 1}),
        json!({"length": 1, "width": -1, "height": 1, "mass": 1}),
        json!({"length": 1, "width": 1, "height": 0, "mass": 1}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 0}),
        json!({"length": 1, "width": 1, "height": 1, "mass": -2}),
        json!({"length": 1, "width": 1, "height": 1}),
        json!({"length": "1", "width": 1, "height": 1, "mass": 1}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 1, "neck_lever": 0}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 1, "neck_lever": -1}),
    ] {
        assert!(handle_op("assess", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn malformed_params_rejected() {
    // Negative b/k invert the morphology semantics (heavier/flatter right
    // faster); max_index<=0 makes priority 0 or 1 by clamp accident.
    for bad in [
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "b": -1}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "k": -0.35}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "max_index": 0}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "max_index": -10}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "b": "x"}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "k": null}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 8, "max_index": true}),
    ] {
        assert!(handle_op("assess", &bad).is_err(), "{bad}");
    }
}

#[test]
fn huge_and_tiny_scaled_not_null() {
    for d in [1e308, 1e-308, 5e-324] {
        let out = assess(json!({"length": d, "width": d, "height": d, "mass": 1,
            "b": 0, "k": 0}));
        approx(out["sphericity_index"].as_f64().unwrap(), 1.0);
        approx(out["flatness_index"].as_f64().unwrap(), 1.0);
        approx(out["righting_time_index"].as_f64().unwrap(), 1.0);
    }
    // Flatness (l+w)/(2h) with l=w=huge, h tiny is genuinely > f64::MAX:
    // reject, never emit JSON null.
    assert!(handle_op(
        "assess",
        &json!({"length": 1e308, "width": 1e308, "height": 1e-308, "mass": 1, "b": 0, "k": 0})
    )
    .is_err());
}

#[test]
fn righting_overflow_rejected_not_null() {
    // exp(k*flatness) overflow, mass**b overflow, and underflow to an
    // invented 0.0 must all reject instead of emitting null/0.
    for bad in [
        json!({"length": 100, "width": 100, "height": 1, "mass": 1, "k": 100}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 1e308, "b": 2, "k": 0}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 1e-308, "b": 2, "k": 0}),
        json!({"length": 1, "width": 1, "height": 1, "mass": 1, "b": 0, "k": 0,
               "neck_lever": 5e-324}),
    ] {
        assert!(handle_op("assess", &bad).is_err(), "{bad}");
    }
}
