use ref_infotaxis::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn entropy_exact() {
    let out = handle_op("entropy", &json!({"probabilities": [0.5, 0.5]})).unwrap();
    approx(out["entropy"].as_f64().unwrap(), std::f64::consts::LN_2);
    // Unnormalized mass normalizes: [2,2] is the same distribution.
    let unnorm = handle_op("entropy", &json!({"probabilities": [2, 2]})).unwrap();
    approx(unnorm["entropy"].as_f64().unwrap(), std::f64::consts::LN_2);
    let certain = handle_op("entropy", &json!({"probabilities": [1, 0]})).unwrap();
    approx(certain["entropy"].as_f64().unwrap(), 0.0);
    let skewed = handle_op("entropy", &json!({"probabilities": [0.25, 0.75]})).unwrap();
    approx(skewed["entropy"].as_f64().unwrap(), 0.5623351446188083);
}

#[test]
fn expected_exact() {
    let out = handle_op(
        "expected",
        &json!({"p_hit": 0.5, "hit_state": [0.5, 0.5], "miss_state": [1, 0]}),
    )
    .unwrap();
    approx(
        out["expected_entropy"].as_f64().unwrap(),
        std::f64::consts::LN_2 / 2.0,
    );
    let hit = handle_op(
        "expected",
        &json!({"p_hit": 1, "hit_state": [0.5, 0.5], "miss_state": [1, 0]}),
    )
    .unwrap();
    approx(
        hit["expected_entropy"].as_f64().unwrap(),
        std::f64::consts::LN_2,
    );
    let miss = handle_op(
        "expected",
        &json!({"p_hit": 0, "hit_state": [0.5, 0.5], "miss_state": [1, 0]}),
    )
    .unwrap();
    approx(miss["expected_entropy"].as_f64().unwrap(), 0.0);
}

#[test]
fn best_action_exact() {
    let out = handle_op(
        "best_action",
        &json!({"actions": {
            "stay": [0, [1, 0], [1, 0]],
            "probe": [0.5, [0.5, 0.5], [1, 0]]
        }}),
    )
    .unwrap();
    assert_eq!(out["action"], json!("stay"));
    approx(out["expected_entropy"].as_f64().unwrap(), 0.0);
    // Tie breaks by action name ascending.
    let tie = handle_op(
        "best_action",
        &json!({"actions": {"b": [0, [1], [1]], "a": [0, [1], [1]]}}),
    )
    .unwrap();
    assert_eq!(tie["action"], json!("a"));
}

#[test]
fn entropy_malformed_rejected() {
    // Negative mass used to be filtered out, yielding negative entropy.
    assert!(handle_op("entropy", &json!({"probabilities": [-1, 2]})).is_err());
    assert!(handle_op("entropy", &json!({"probabilities": [0, 0]})).is_err());
    assert!(handle_op("entropy", &json!({"probabilities": []})).is_err());
    assert!(handle_op("entropy", &json!({"probabilities": ["0.5", 0.5]})).is_err());
    for eps in [json!(0), json!(-1), json!(1), json!(2), json!("1e-12")] {
        assert!(
            handle_op("entropy", &json!({"probabilities": [0.5, 0.5], "eps": eps})).is_err(),
            "eps {eps}"
        );
    }
}

#[test]
fn entropy_overflow_scaled() {
    // Sum overflows to inf; scaled computation still gives ln2, not 0.
    let out = handle_op("entropy", &json!({"probabilities": [1e308, 1e308]})).unwrap();
    approx(out["entropy"].as_f64().unwrap(), std::f64::consts::LN_2);
    let certain = handle_op("entropy", &json!({"probabilities": [1e308, 0]})).unwrap();
    approx(certain["entropy"].as_f64().unwrap(), 0.0);
}

#[test]
fn best_action_malformed_rejected() {
    assert!(handle_op("best_action", &json!({"actions": {}})).is_err());
    assert!(handle_op("best_action", &json!({"actions": {"a": [0.5, [1, 0]]}})).is_err());
    assert!(handle_op(
        "best_action",
        &json!({"actions": {"a": [1.5, [1, 0], [1, 0]]}})
    )
    .is_err());
    assert!(handle_op(
        "best_action",
        &json!({"actions": {"a": ["0.5", [1, 0], [1, 0]]}})
    )
    .is_err());
    assert!(handle_op("best_action", &json!({"actions": {"": [0, [1], [1]]}})).is_err());
    assert!(handle_op(
        "best_action",
        &json!({"actions": {"a": [0.5, [-1, 2], [1, 0]]}})
    )
    .is_err());
    assert!(handle_op(
        "expected",
        &json!({"p_hit": 0.5, "hit_state": [-1, 2], "miss_state": [1, 0]})
    )
    .is_err());
}
