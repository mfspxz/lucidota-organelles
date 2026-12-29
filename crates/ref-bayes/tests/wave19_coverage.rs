use ref_bayes::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn marginal_exact() {
    let out = handle_op(
        "marginal",
        &json!({"prior": 0.01, "likelihood": 0.99, "false_positive": 0.05}),
    )
    .unwrap();
    approx(out["marginal"].as_f64().unwrap(), 0.0594);
    let p0 = handle_op(
        "marginal",
        &json!({"prior": 0, "likelihood": 0.99, "false_positive": 0.05}),
    )
    .unwrap();
    approx(p0["marginal"].as_f64().unwrap(), 0.05);
    let p1 = handle_op(
        "marginal",
        &json!({"prior": 1, "likelihood": 0.99, "false_positive": 0.05}),
    )
    .unwrap();
    approx(p1["marginal"].as_f64().unwrap(), 0.99);
}

#[test]
fn update_exact() {
    let out = handle_op(
        "update",
        &json!({"prior": 0.01, "likelihood": 0.99, "marginal": 0.0594}),
    )
    .unwrap();
    approx(out["posterior"].as_f64().unwrap(), 1.0 / 6.0);
    let p0 = handle_op(
        "update",
        &json!({"prior": 0, "likelihood": 0.99, "marginal": 0.05}),
    )
    .unwrap();
    approx(p0["posterior"].as_f64().unwrap(), 0.0);
    let p1 = handle_op(
        "update",
        &json!({"prior": 1, "likelihood": 0.5, "marginal": 0.5}),
    )
    .unwrap();
    approx(p1["posterior"].as_f64().unwrap(), 1.0);
}

#[test]
fn posterior_exact_composition() {
    let out = handle_op(
        "posterior",
        &json!({"prior": 0.01, "likelihood": 0.99, "false_positive": 0.05}),
    )
    .unwrap();
    approx(out["marginal"].as_f64().unwrap(), 0.0594);
    approx(out["posterior"].as_f64().unwrap(), 1.0 / 6.0);
    let sym = handle_op(
        "posterior",
        &json!({"prior": 0.5, "likelihood": 0.8, "false_positive": 0.2}),
    )
    .unwrap();
    approx(sym["marginal"].as_f64().unwrap(), 0.5);
    approx(sym["posterior"].as_f64().unwrap(), 0.8);
}

#[test]
fn marginal_range_rejected() {
    for bad in [
        json!({"prior": -0.1, "likelihood": 0.9, "false_positive": 0.1}),
        json!({"prior": 1.1, "likelihood": 0.9, "false_positive": 0.1}),
        json!({"prior": 0.5, "likelihood": 2, "false_positive": 0.1}),
        json!({"prior": 0.5, "likelihood": 0.9, "false_positive": -1}),
    ] {
        assert!(handle_op("marginal", &bad).is_err(), "{bad}");
        assert!(handle_op("posterior", &bad).is_err(), "{bad}");
    }
}

#[test]
fn update_range_and_inconsistent_rejected() {
    // Posterior is a probability: inputs yielding 8.1 / negative / >1 are wrong values.
    for bad in [
        json!({"prior": 2, "likelihood": 0.9, "marginal": 0.5}),
        json!({"prior": -0.5, "likelihood": 0.9, "marginal": 0.5}),
        json!({"prior": 0.5, "likelihood": 2, "marginal": 0.5}),
        json!({"prior": 0.5, "likelihood": -1, "marginal": 0.5}),
        json!({"prior": 0.5, "likelihood": 0.9, "marginal": 0}),
        json!({"prior": 0.5, "likelihood": 0.9, "marginal": -0.5}),
        json!({"prior": 0.5, "likelihood": 0.9, "marginal": 1.5}),
        json!({"prior": 0.9, "likelihood": 0.9, "marginal": 0.1}),
    ] {
        assert!(handle_op("update", &bad).is_err(), "{bad}");
    }
}

#[test]
fn posterior_zero_marginal_and_mistyped_rejected() {
    // P(E)=0: conditioning on impossible evidence has no posterior.
    assert!(handle_op(
        "posterior",
        &json!({"prior": 0, "likelihood": 0.9, "false_positive": 0})
    )
    .is_err());
    assert!(handle_op(
        "posterior",
        &json!({"prior": "0.5", "likelihood": 0.9, "false_positive": 0.1})
    )
    .is_err());
    assert!(handle_op("marginal", &json!({"prior": 0.5, "likelihood": 0.9})).is_err());
    assert!(handle_op("update", &json!({"prior": 0.5, "likelihood": 0.9})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}
