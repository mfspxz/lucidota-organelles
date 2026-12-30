use ref_capybara::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_and_op_rejected() {
    // Typo'd delta_max silently fell back to 1.0.
    assert!(handle_op(
        "evasion_delta",
        &json!({"t": 0, "t_max": 10, "delta_maxx": 5.0})
    )
    .is_err());
    assert!(handle_op(
        "social",
        &json!({"x": [1.0], "g_best": [2.0], "r1": 0.5, "delta": 1.0})
    )
    .is_err());
    assert!(handle_op(
        "predator",
        &json!({"x": [1.0], "delta": 1.0, "r2": 0.5, "k": 1})
    )
    .is_err());
    assert!(handle_op(
        "clamp",
        &json!({"x": [1.0], "lower": 0.0, "upper": 2.0, "seed": 7})
    )
    .is_err());
    assert!(handle_op("social", &json!([])).is_err());
    assert!(handle_op("clamp", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn seed_validated_even_when_draw_supplied() {
    // Mistyped seed was silently ignored when r1/r2 was present.
    assert!(handle_op(
        "social",
        &json!({"x": [1.0], "g_best": [2.0], "r1": 0.5, "seed": "7"})
    )
    .is_err());
    assert!(handle_op(
        "predator",
        &json!({"x": [1.0], "delta": 1.0, "r2": 0.5, "seed": 1.5})
    )
    .is_err());
    assert!(handle_op(
        "social",
        &json!({"x": [1.0], "g_best": [2.0], "r1": 0.5, "seed": true})
    )
    .is_err());
    // Valid seed alongside a draw is accepted; draw wins.
    let out = handle_op(
        "social",
        &json!({"x": [1.0], "g_best": [3.0], "r1": 0.5, "seed": 7}),
    )
    .unwrap();
    assert_eq!(out["x"], json!([2.0]));
    assert_eq!(out["r1"], json!(0.5));
}

#[test]
fn dimension_caps() {
    let big = vec![1.0; 100_001];
    assert!(handle_op("social", &json!({"x": big, "g_best": big, "r1": 0.5})).is_err());
    assert!(handle_op("predator", &json!({"x": big, "delta": 1.0, "r2": 0.5})).is_err());
    assert!(handle_op("clamp", &json!({"x": big, "lower": 0.0, "upper": 2.0})).is_err());
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op("predator", &json!({"x": [-0.0], "delta": 0.0, "r2": 0.5})).unwrap();
    assert!(out["x"][0].as_f64().unwrap().is_sign_positive(), "{out}");
    let out = handle_op("clamp", &json!({"x": [-0.0], "lower": -1.0, "upper": 1.0})).unwrap();
    assert!(out["x"][0].as_f64().unwrap().is_sign_positive(), "{out}");
    let out = handle_op("clamp", &json!({"x": [5.0], "lower": -0.0, "upper": -0.0})).unwrap();
    assert!(out["x"][0].as_f64().unwrap().is_sign_positive(), "{out}");
    let out = handle_op(
        "evasion_delta",
        &json!({"t": 0, "t_max": 10, "delta_max": -0.0}),
    )
    .unwrap();
    assert!(out["delta"].as_f64().unwrap().is_sign_positive(), "{out}");
    let out = handle_op("social", &json!({"x": [1.0], "g_best": [1.0], "r1": -0.0})).unwrap();
    assert!(out["r1"].as_f64().unwrap().is_sign_positive(), "{out}");
}

#[test]
fn evasion_numeric_edges() {
    // t past t_max clamps to the schedule end (preserved).
    let a = handle_op("evasion_delta", &json!({"t": 10, "t_max": 10})).unwrap();
    let b = handle_op("evasion_delta", &json!({"t": 999, "t_max": 10})).unwrap();
    assert_eq!(a["delta"], b["delta"]);
    // Huge alpha decays to zero, never NaN/null.
    let out = handle_op(
        "evasion_delta",
        &json!({"t": 5, "t_max": 10, "alpha": 1e308}),
    )
    .unwrap();
    assert_eq!(out["delta"], json!(0.0));
    // Huge delta_max at t=0 stays finite.
    let out = handle_op(
        "evasion_delta",
        &json!({"t": 0, "t_max": 10, "delta_max": 1.7e308}),
    )
    .unwrap();
    assert_eq!(out["delta"].as_f64().unwrap(), 1.7e308);
    assert!(handle_op(
        "evasion_delta",
        &json!({"t": 0, "t_max": 10, "alpha": null})
    )
    .is_err());
    assert!(handle_op("evasion_delta", &json!({"t": 1.5, "t_max": 10})).is_err());
}

#[test]
fn valid_semantics_preserved() {
    // Defaults: k=1, delta_max=1, alpha=3; seeded draw deterministic.
    let a = handle_op("social", &json!({"x": [0.0], "g_best": [1.0], "seed": 42})).unwrap();
    let b = handle_op("social", &json!({"x": [0.0], "g_best": [1.0], "seed": 42})).unwrap();
    assert_eq!(a, b);
    let r = a["r1"].as_f64().unwrap();
    assert!((0.0..1.0).contains(&r));
    let out = handle_op(
        "social",
        &json!({"x": [2.0], "g_best": [1.0], "k": 2, "r1": 1.0}),
    )
    .unwrap();
    assert_eq!(out["x"], json!([-1.0]));
    let out = handle_op("evasion_delta", &json!({"t": 0, "t_max": 10})).unwrap();
    assert_eq!(out["delta"], json!(1.0));
}
