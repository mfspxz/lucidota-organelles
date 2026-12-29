use ref_counterfactual::handle_op;
use serde_json::json;

fn base() -> serde_json::Value {
    json!({"treatment": "t", "outcome": "y",
           "data": {"t": [1, 1, 0, 0], "y": [10, 12, 4, 6]}})
}

#[test]
fn estimate_exact() {
    // Treated mean 11, control mean 5, ATE 6; pstdev(y)=sqrt(10).
    let out = handle_op("estimate", &base()).unwrap();
    assert_eq!(out["ate_estimate"], json!(6.0));
    let ci = out["ate_confidence_interval"].as_array().unwrap();
    assert!((ci[0].as_f64().unwrap() - 2.8377223398316205).abs() < 1e-12);
    assert!((ci[1].as_f64().unwrap() - 9.16227766016838).abs() < 1e-12);
    assert_eq!(out["refutation_passed"], json!(true));
    assert_eq!(out["confounders"], json!([]));
    let mut v = base();
    v["confounders"] = json!(["age"]);
    let out = handle_op("estimate", &v).unwrap();
    assert_eq!(out["confounders"], json!(["age"]));
}

#[test]
fn estimate_none_cases_labelled() {
    // Single arm: ATE null, refutation_passed false (preserved, labelled).
    let out = handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [1, 1], "y": [1, 2]}}),
    )
    .unwrap();
    assert_eq!(out["ate_estimate"], json!(null));
    assert_eq!(out["ate_confidence_interval"], json!(null));
    assert_eq!(out["refutation_passed"], json!(false));
    // Empty columns: null, not zero.
    let out = handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y", "data": {"t": [], "y": []}}),
    )
    .unwrap();
    assert_eq!(out["ate_estimate"], json!(null));
    assert_eq!(out["refutation_passed"], json!(false));
}

#[test]
fn estimate_strict_columns() {
    // Missing column must not launder to a null estimate.
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y", "data": {"t": [1, 0]}})
    )
    .is_err());
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y", "data": "x"})
    )
    .is_err());
    assert!(handle_op("estimate", &json!({"treatment": "t", "outcome": "y"})).is_err());
    // Treatment == outcome, blank names.
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "t", "data": {"t": [1, 0]}})
    )
    .is_err());
    assert!(handle_op(
        "estimate",
        &json!({"treatment": " ", "outcome": "y", "data": {"y": [1, 0]}})
    )
    .is_err());
    // Length mismatch.
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [1, 0, 1], "y": [1, 2]}})
    )
    .is_err());
    // Non-binary treatment values must not be silently thresholded.
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [2, 0], "y": [1, 2]}})
    )
    .is_err());
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [0.5, 0], "y": [1, 2]}})
    )
    .is_err());
    assert!(handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [-1, 0], "y": [1, 2]}})
    )
    .is_err());
}

#[test]
fn estimate_overflow_finite() {
    // Sum-overflow class: means/spread must stay finite (was inf -> JSON
    // null with refutation_passed=true).
    let out = handle_op(
        "estimate",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [1, 1, 0, 0], "y": [1e308, 1e308, 0.0, 0.0]}}),
    )
    .unwrap();
    assert_eq!(out["ate_estimate"], json!(1e308));
    let ci = out["ate_confidence_interval"].as_array().unwrap();
    assert_eq!(ci[0], json!(5e307));
    assert_eq!(ci[1], json!(1.5e308));
    assert_eq!(out["refutation_passed"], json!(true));
}

#[test]
fn heterogeneous_and_confounders_strict() {
    let out = handle_op("heterogeneous", &base()).unwrap();
    assert_eq!(out["overall"], json!(6.0));
    // No estimate must be null, not a vacuous 0.0 effect.
    let out = handle_op(
        "heterogeneous",
        &json!({"treatment": "t", "outcome": "y",
                "data": {"t": [1, 1], "y": [1, 2]}}),
    )
    .unwrap();
    assert_eq!(out["overall"], json!(null));
    // Confounders mistyped/dup/blank/colliding rejected, not dropped.
    for bad in [
        json!("age"),
        json!([42]),
        json!(["age", "age"]),
        json!([" "]),
        json!(["t"]),
        json!(["y"]),
    ] {
        let mut v = base();
        v["confounders"] = bad;
        assert!(handle_op("estimate", &v).is_err(), "confounders {v}");
    }
}

#[test]
fn refutation_strict() {
    let out = handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": true}),
    )
    .unwrap();
    assert_eq!(out["placebo_treatment"], json!(true));
    assert_eq!(out["data_subset"], json!(true));
    assert_eq!(out["random_common_cause"], json!(true));
    // Null ATE never passes (preserved).
    let out = handle_op(
        "refutation",
        &json!({"ate_estimate": null, "refutation_passed": true, "methods": ["x"]}),
    )
    .unwrap();
    assert_eq!(out["x"], json!(false));
    // Mistyped ATE must not count as an estimate (vacuous pass).
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": "6", "refutation_passed": true})
    )
    .is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": true, "refutation_passed": true})
    )
    .is_err());
    assert!(handle_op("refutation", &json!({"refutation_passed": true})).is_err());
    // Mistyped passed flag.
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": "true"})
    )
    .is_err());
    // Present-but-empty/mistyped methods must not substitute defaults.
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": true, "methods": []})
    )
    .is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": true, "methods": [42]})
    )
    .is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": true,
                "methods": ["x", "x"]})
    )
    .is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate": 6.0, "refutation_passed": true, "methods": [" "]})
    )
    .is_err());
}
