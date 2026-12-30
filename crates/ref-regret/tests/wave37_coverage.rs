use ref_regret::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"actions": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd optional must not silently fall back to its default.
    assert!(handle_op(
        "rank",
        &json!({"actions": [{"id": "a", "expected_value": 5, "costt": 100}]})
    )
    .is_err());
    assert!(handle_op(
        "strategy",
        &json!({"actions": [{"id": "a", "expected_value": 5}],
                "counterfactuals": [{"action_id": "a", "outcome_value": 10, "probabilty": 0.0}]})
    )
    .is_err());
    // Stray top-level field rejected; counterfactuals is accepted by
    // rank for strategy-input parity but must be valid.
    assert!(handle_op("rank", &json!({"actions": [], "temperature": 2})).is_err());
    assert!(handle_op(
        "rank",
        &json!({"actions": [], "counterfactuals": [{"action_id": "ghost", "outcome_value": 1}]})
    )
    .is_err());
    // Non-object input and non-object action/counterfactual.
    assert!(handle_op("rank", &json!([1, 2])).is_err());
    assert!(handle_op("rank", &json!({"actions": [["a", 1]]})).is_err());
    assert!(handle_op(
        "strategy",
        &json!({"actions": [], "counterfactuals": [["a", 1]]})
    )
    .is_err());
}

#[test]
fn caps_enforced() {
    let actions: Vec<_> = (0..100_001)
        .map(|i| json!({"id": format!("a{i}"), "expected_value": 1}))
        .collect();
    assert!(handle_op("rank", &json!({"actions": actions})).is_err());
    let cfs: Vec<_> = (0..100_001)
        .map(|_| json!({"action_id": "a", "outcome_value": 1}))
        .collect();
    assert!(handle_op(
        "strategy",
        &json!({"actions": [{"id": "a", "expected_value": 1}], "counterfactuals": cfs})
    )
    .is_err());
}

#[test]
fn defaults_and_exact_preserved() {
    // Absent cost/risk default 0; absent probability defaults 1.
    let out = handle_op(
        "strategy",
        &json!({"actions": [{"id": "a", "expected_value": 1}, {"id": "b", "expected_value": 1}],
                "counterfactuals": [{"action_id": "a", "outcome_value": 0}]}),
    )
    .unwrap();
    assert_eq!(out["weights"]["a"], json!(0.5));
    assert_eq!(out["weights"]["b"], json!(0.5));
}

#[test]
fn extreme_softmax_exact() {
    // v-best underflows to -inf for the loser: weight exactly 0/1.
    let out = handle_op(
        "strategy",
        &json!({"actions": [{"id": "a", "expected_value": 1.7e308},
                            {"id": "b", "expected_value": -1.7e308}]}),
    )
    .unwrap();
    assert_eq!(out["weights"]["a"], json!(1.0));
    assert_eq!(out["weights"]["b"], json!(0.0));
}

#[test]
fn negative_zero_score_normalized() {
    let out = handle_op(
        "rank",
        &json!({"actions": [{"id": "a", "expected_value": -0.0}]}),
    )
    .unwrap();
    let s = out["ranking"][0]["score"].as_f64().unwrap();
    assert_eq!(s, 0.0);
    assert!(!s.is_sign_negative());
}
