use ref_regret::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn acts() -> serde_json::Value {
    json!({"actions": [
        {"id": "a", "expected_value": 10, "cost": 2, "risk": 1},
        {"id": "b", "expected_value": 5},
        {"id": "c", "expected_value": 6, "cost": 1}
    ], "counterfactuals": [
        {"action_id": "a", "outcome_value": 4, "probability": 0.5}
    ]})
}

#[test]
fn strategy_exact() {
    // Values: a = 10-2-1 + 4*0.5 = 9, b = 5, c = 6-1 = 5.
    // Softmax shifted by best: [1, e^-4, e^-4] / (1 + 2e^-4).
    let out = handle_op("strategy", &acts()).unwrap();
    assert_eq!(out["n_actions"], json!(3));
    approx(out["weights"]["a"].as_f64().unwrap(), 0.9646631559719038);
    approx(out["weights"]["b"].as_f64().unwrap(), 0.017668422014048047);
    approx(out["weights"]["c"].as_f64().unwrap(), 0.017668422014048047);
}

#[test]
fn rank_exact() {
    let out = handle_op("rank", &acts()).unwrap();
    assert_eq!(
        out["ranking"],
        json!([{"id": "a", "score": 7.0}, {"id": "b", "score": 5.0},
               {"id": "c", "score": 5.0}])
    );
}

#[test]
fn empty_exact() {
    let out = handle_op("strategy", &json!({"actions": []})).unwrap();
    assert_eq!(out["weights"], json!({}));
    assert_eq!(out["n_actions"], json!(0));
    let out = handle_op("rank", &json!({"actions": []})).unwrap();
    assert_eq!(out["ranking"], json!([]));
}

#[test]
fn malformed_action_ids_rejected() {
    assert!(handle_op(
        "rank",
        &json!({"actions": [
            {"id": "a", "expected_value": 1},
            {"id": "a", "expected_value": 2}
        ]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"actions": [{"id": "  ", "expected_value": 1}]})
    )
    .is_err());
}

#[test]
fn malformed_counterfactuals_rejected() {
    let base = json!({"actions": [{"id": "a", "expected_value": 1}]});
    for cf in [
        json!({"action_id": "a"}),
        json!([{"action_id": "ghost", "outcome_value": 1}]),
        json!([
            {"action_id": "a", "outcome_value": 1},
            {"action_id": "a", "outcome_value": 2}
        ]),
        json!([{"action_id": "a", "outcome_value": 1, "probability": 1.5}]),
        json!([{"action_id": "a", "outcome_value": 1, "probability": -0.1}]),
        json!([{"action_id": "a", "outcome_value": 1, "probability": "0.5"}]),
    ] {
        let mut input = base.clone();
        input["counterfactuals"] = cf.clone();
        assert!(handle_op("strategy", &input).is_err(), "cf {cf}");
    }
    // Malformed counterfactuals are not skipped just because there
    // are no actions.
    assert!(handle_op(
        "strategy",
        &json!({"actions": [], "counterfactuals": "nope"})
    )
    .is_err());
}

#[test]
fn overflow_rejected() {
    // EV - cost overflows to +inf: score/weights must not become
    // JSON null.
    assert!(handle_op(
        "rank",
        &json!({"actions": [{"id": "a", "expected_value": 1e308, "cost": -1e308}]})
    )
    .is_err());
    assert!(handle_op(
        "strategy",
        &json!({"actions": [{"id": "a", "expected_value": 1e308}],
                "counterfactuals": [{"action_id": "a", "outcome_value": 1e308}]})
    )
    .is_err());
}
