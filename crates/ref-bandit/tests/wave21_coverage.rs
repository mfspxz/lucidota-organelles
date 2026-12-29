use ref_bandit::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn update_exact() {
    let out = handle_op(
        "update",
        &json!({
        "policy": {"a": [1.0, 1.0]},
        "updates": [{"action_id": "a", "reward": 0.5},
                    {"action_id": "b", "reward": 1.0},
                    {"action_id": "b", "reward": 0.0}]}),
    )
    .unwrap();
    assert_eq!(out["policy"]["a"], json!([1.5, 2.0]));
    assert_eq!(out["policy"]["b"], json!([1.0, 2.0]));
    approx(out["rewards"]["a"].as_f64().unwrap(), 0.75);
    approx(out["rewards"]["b"].as_f64().unwrap(), 0.5);
}

#[test]
fn linucb_exact() {
    // a: reward 1.0 + 0.1/sqrt(2) = 1.0707; b: 0 + 0.1 = 0.1. a wins.
    let out = handle_op(
        "select",
        &json!({"actions": ["a", "b"],
        "policy": {"a": [1.0, 1.0], "b": [0.0, 0.0]}}),
    )
    .unwrap();
    assert_eq!(out["action_id"], json!("a"));
    assert_eq!(out["algorithm"], json!("linucb"));
    approx(out["propensity"].as_f64().unwrap(), 0.5);
    approx(out["expected_reward"].as_f64().unwrap(), 1.0);
    approx(
        out["confidence_bound"].as_f64().unwrap(),
        1.0 / 2.0f64.sqrt(),
    );
    // No policy: tie keeps first action. Context scale = ||[3,4]|| = 5
    // widens exploration: b (n=0) gets 0.5, a (n=99) gets 0.05.
    let tie = handle_op("select", &json!({"actions": ["x", "y"]})).unwrap();
    assert_eq!(tie["action_id"], json!("x"));
    let ctx = handle_op(
        "select",
        &json!({"actions": ["a", "b"],
        "policy": {"a": [0.0, 99.0], "b": [0.0, 0.0]},
        "context": {"u": 3.0, "v": 4.0}}),
    )
    .unwrap();
    assert_eq!(ctx["action_id"], json!("b"));
    // Huge context values: scaled norm must not overflow to inf scores.
    let huge = handle_op(
        "select",
        &json!({"actions": ["a", "b"],
        "policy": {"a": [0.0, 99.0], "b": [0.0, 0.0]},
        "context": {"u": 1e308, "v": 1e308}}),
    )
    .unwrap();
    assert_eq!(huge["action_id"], json!("b"));
}

#[test]
fn epsilon_greedy_and_thompson_deterministic() {
    // CPython Random(7).random() = 0.3238... < epsilon 0.5 explores;
    // randbelow(3) then draws index 0.
    let out = handle_op(
        "select",
        &json!({"actions": ["a", "b", "c"],
        "algorithm": "epsilon_greedy", "epsilon": 0.5, "seed": 7,
        "policy": {"c": [100.0, 1.0]}}),
    )
    .unwrap();
    assert_eq!(out["action_id"], json!("a"));
    // epsilon 0 never explores: greedy linucb branch picks c.
    let greedy = handle_op(
        "select",
        &json!({"actions": ["a", "b", "c"],
        "algorithm": "epsilon_greedy", "epsilon": 0.0, "seed": 7,
        "policy": {"c": [100.0, 1.0]}}),
    )
    .unwrap();
    assert_eq!(greedy["action_id"], json!("c"));
    // Thompson with a dominant arm is deterministic at this seed/policy.
    let th = handle_op(
        "select",
        &json!({"actions": ["a", "b"],
        "algorithm": "thompson", "seed": 7,
        "policy": {"a": [100.0, 100.0], "b": [0.0, 100.0]}}),
    )
    .unwrap();
    assert_eq!(th["action_id"], json!("a"));
    assert_eq!(th["algorithm"], json!("thompson"));
}

#[test]
fn select_mistypes_rejected_not_defaulted() {
    // Unknown/mistyped algorithm silently ran linucb while echoing the
    // requested name; epsilon/seed mistypes silently became 0.1/7.
    assert!(handle_op("select", &json!({"actions": ["a"], "algorithm": "thompsn"})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "algorithm": 7})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "epsilon": "0.1"})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "epsilon": 2})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "epsilon": -0.5})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "seed": "7"})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "seed": 7.5})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a", "a"]})).is_err());
    assert!(handle_op("select", &json!({"actions": [""]})).is_err());
    assert!(handle_op("select", &json!({"actions": []})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "context": {"u": "x"}})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "context": [1, 2]})).is_err());
}

#[test]
fn policy_mistypes_rejected_not_dropped() {
    // Mistyped policy entries were silently dropped/zeroed; negative n
    // flipped reward sign and made confidence_bound inf/NaN (JSON null);
    // reward total/n overflow produced inf/NaN into Thompson's beta
    // sampler (non-terminating gamma loop).
    assert!(handle_op("select", &json!({"actions": ["a"], "policy": "x"})).is_err());
    assert!(handle_op("select", &json!({"actions": ["a"], "policy": {"a": [1.0]}})).is_err());
    assert!(handle_op(
        "select",
        &json!({"actions": ["a"], "policy": {"a": ["1", 1.0]}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"actions": ["a"], "policy": {"a": [1.0, -1.0]}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"actions": ["a"], "policy": {"a": [1.0, -2.0]}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"actions": ["a"], "algorithm": "thompson",
        "policy": {"a": [1e308, 1e-308]}})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"policy": {"a": [1.0, -1.0]},
        "updates": [{"action_id": "a", "reward": 1.0}]})
    )
    .is_err());
}

#[test]
fn update_overflow_and_mistypes_rejected() {
    assert!(handle_op(
        "update",
        &json!({"policy": {"a": [1e308, 1.0]},
        "updates": [{"action_id": "a", "reward": 1e308}]})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({
        "updates": [{"action_id": "", "reward": 1.0}]})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({
        "updates": [{"action_id": "a", "reward": "1"}]})
    )
    .is_err());
    assert!(handle_op("update", &json!({"updates": "x"})).is_err());
    assert!(handle_op(
        "select",
        &json!({"actions": ["a"],
        "policy": {"a": [1e308, 1.0]}})
    )
    .is_ok());
}
