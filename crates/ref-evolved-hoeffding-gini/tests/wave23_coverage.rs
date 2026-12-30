use ref_evolved_hoeffding_gini::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-12, "{v} vs {want}");
}

#[test]
fn bound_and_split_exact() {
    let out = handle_op("bound", &json!({"r": 1, "delta": 0.05, "n": 100})).unwrap();
    approx(&out["epsilon"], 0.12238734153404082);
    // Gap 0.3 > epsilon: split.
    let out = handle_op(
        "should_split",
        &json!({"best_gain": 0.4, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 100}),
    )
    .unwrap();
    assert_eq!(out["should_split"], json!(true));
    assert_eq!(out["reason"], json!("gap_exceeds_bound"));
    approx(&out["gain_gap"], 0.3);
    // Small gap, epsilon >= tie 0.05: wait.
    let out = handle_op(
        "should_split",
        &json!({"best_gain": 0.11, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 100}),
    )
    .unwrap();
    assert_eq!(out["should_split"], json!(false));
    assert_eq!(out["reason"], json!("wait"));
    // Huge n: gap 0.0001 <= epsilon 0.00122 < tie 0.05: split on tie.
    let out = handle_op(
        "should_split",
        &json!({"best_gain": 0.1001, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 1000000}),
    )
    .unwrap();
    assert_eq!(out["should_split"], json!(true));
    assert_eq!(out["reason"], json!("tie_threshold"));
}

#[test]
fn bound_split_strict() {
    // wave76: r*r overflowed here although epsilon = 1e308*sqrt(ln20/200)
    // is finite (~1.22e307); the old assertion encoded that overflow.
    // A genuinely overflowing epsilon must still reject, not emit null.
    let o = handle_op("bound", &json!({"r": 1e308, "delta": 0.05, "n": 100})).unwrap();
    assert!(o["epsilon"].as_f64().unwrap().is_finite());
    assert!(handle_op("bound", &json!({"r": 1e308, "delta": 5e-324, "n": 1})).is_err());
    assert!(handle_op("bound", &json!({"r": 1, "delta": 1, "n": 100})).is_err());
    assert!(handle_op("bound", &json!({"r": 1, "delta": 0.05, "n": 2.5})).is_err());
    // Gains are Gini gains: in [0,1], best >= second.
    assert!(handle_op(
        "should_split",
        &json!({"best_gain": 0.1, "second_best_gain": 0.4, "r": 1,
                "delta": 0.05, "n": 100})
    )
    .is_err());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain": 2, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 100})
    )
    .is_err());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain": 0.4, "second_best_gain": -0.1, "r": 1,
                "delta": 0.05, "n": 100})
    )
    .is_err());
    // Tie threshold in [0,1].
    assert!(handle_op(
        "should_split",
        &json!({"best_gain": 0.4, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 100, "tie_threshold": -0.1})
    )
    .is_err());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain": 0.4, "second_best_gain": 0.1, "r": 1,
                "delta": 0.05, "n": 100, "tie_threshold": 2})
    )
    .is_err());
}

#[test]
fn gini_exact() {
    let out = handle_op("gini_coefficient", &json!({"values": [1, 2, 3, 4]})).unwrap();
    approx(&out["gini"], 0.25);
    let out = handle_op("gini_coefficient", &json!({"values": [0, 10]})).unwrap();
    approx(&out["gini"], 0.5);
    let out = handle_op("gini_coefficient", &json!({"values": [0, 0]})).unwrap();
    approx(&out["gini"], 0.0);
    let out = handle_op("gini_coefficient", &json!({"values": [5]})).unwrap();
    approx(&out["gini"], 0.0);
    // Unsorted input same result.
    let out = handle_op("gini_coefficient", &json!({"values": [4, 1, 3, 2]})).unwrap();
    approx(&out["gini"], 0.25);
}

#[test]
fn gini_strict_and_overflow() {
    // Negative values must reject even when sum == 0 (was bypassed -> 0.0).
    assert!(handle_op("gini_coefficient", &json!({"values": [-1, 1]})).is_err());
    assert!(handle_op("gini_coefficient", &json!({"values": [-5]})).is_err());
    // Empty values: no data, not a vacuous 0.0.
    assert!(handle_op("gini_coefficient", &json!({"values": []})).is_err());
    // Sum overflow must stay finite (was NaN -> JSON null).
    let out = handle_op("gini_coefficient", &json!({"values": [1e308, 1e308]})).unwrap();
    approx(&out["gini"], 0.0);
    let out = handle_op("gini_coefficient", &json!({"values": [0.0, 1e308]})).unwrap();
    approx(&out["gini"], 0.5);
}

#[test]
fn impurity_gain_exact() {
    let out = handle_op("impurity", &json!({"counts": [30, 70]})).unwrap();
    approx(&out["impurity"], 0.42);
    let out = handle_op("impurity", &json!({"counts": [100]})).unwrap();
    approx(&out["impurity"], 0.0);
    let out = handle_op("impurity", &json!({"counts": [50, 50]})).unwrap();
    approx(&out["impurity"], 0.5);
    // Gain: 0.5 - 0.5*0.32 - 0.5*0.32 = 0.18.
    let out = handle_op(
        "gain",
        &json!({"parent": [50, 50], "left": [40, 10], "right": [10, 40]}),
    )
    .unwrap();
    approx(&out["gain"], 0.18);
    let out = handle_op(
        "gains",
        &json!({"parent": [50, 50],
                "splits": {"a": [[40, 10], [10, 40]],
                           "b": [[25, 25], [25, 25]]}}),
    )
    .unwrap();
    approx(&out["gains"]["a"], 0.18);
    approx(&out["gains"]["b"], 0.0);
    // Score: gain + epsilon with n_samples default 1 (preserved).
    let out = handle_op(
        "score",
        &json!({"parent": [50, 50], "left": [40, 10], "right": [10, 40]}),
    )
    .unwrap();
    approx(&out["gain"], 0.18);
    approx(&out["epsilon"], 1.4194231068887775);
}

#[test]
fn counts_strict_and_hybrid() {
    // Negative / empty / all-zero counts rejected (was -4.0 / vacuous 0).
    assert!(handle_op("impurity", &json!({"counts": [-5, 10]})).is_err());
    assert!(handle_op("impurity", &json!({"counts": []})).is_err());
    assert!(handle_op("impurity", &json!({"counts": [0, 0]})).is_err());
    // Split must partition the parent.
    assert!(handle_op(
        "gain",
        &json!({"parent": [50, 50], "left": [40, 10], "right": [10, 30]})
    )
    .is_err());
    assert!(handle_op(
        "gain",
        &json!({"parent": [50, 50], "left": [40, 10, 0], "right": [10, 40, 0]})
    )
    .is_err());
    assert!(handle_op(
        "gain",
        &json!({"parent": [50, 50], "left": [-10, 60], "right": [60, -10]})
    )
    .is_err());
    // Hybrid exact: best gain 0.18, gap 0.18 > epsilon 0.0449 at n=1000.
    let out = handle_op(
        "hybrid",
        &json!({"parent": [50, 50], "n_samples": 1000,
                "splits": {"a": [[40, 10], [10, 40]],
                           "b": [[25, 25], [25, 25]]}}),
    )
    .unwrap();
    assert_eq!(out["should_split"], json!(true));
    assert_eq!(out["chosen_attr"], json!("a"));
    approx(&out["epsilon"], 0.04488609981241175);
    approx(&out["gain_gap"], 0.18);
    // No candidates: labelled no-split (preserved).
    let out = handle_op("hybrid", &json!({"parent": [50, 50], "splits": {}})).unwrap();
    assert_eq!(out["should_split"], json!(false));
    assert_eq!(out["reason"], json!("no_candidates"));
    // Mistyped n_samples must not silently become 1.
    assert!(handle_op(
        "hybrid",
        &json!({"parent": [50, 50], "n_samples": "1000",
                "splits": {"a": [[40, 10], [10, 40]]}})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"parent": [50, 50], "left": [40, 10], "right": [10, 40],
                "n_samples": "1000"})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"parent": [50, 50], "n_samples": 0,
                "splits": {"a": [[40, 10], [10, 40]]}})
    )
    .is_err());
    // Split pair extra elements / blank attribute rejected.
    assert!(handle_op(
        "gains",
        &json!({"parent": [50, 50],
                "splits": {"a": [[40, 10], [10, 40], [0, 0]]}})
    )
    .is_err());
    assert!(handle_op(
        "gains",
        &json!({"parent": [50, 50], "splits": {" ": [[40, 10], [10, 40]]}})
    )
    .is_err());
}
