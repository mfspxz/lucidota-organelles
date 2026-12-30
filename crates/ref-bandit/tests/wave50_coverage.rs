use ref_bandit::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op(
        "update",
        &json!({"policy":{"a":[1.0,1.0]},"updates":[{"action_id":"a","reward":0.5}]}),
    )
    .unwrap();
    assert_eq!(v["policy"]["a"], json!([1.5, 2.0]));
    let v = handle_op(
        "select",
        &json!({"actions":["a","b"],"policy":{"a":[1.0,1.0],"b":[0.0,0.0]}}),
    )
    .unwrap();
    assert_eq!(v["action_id"], "a");
    let v = handle_op("update", &json!({"updates":[]})).unwrap();
    assert_eq!(v["policy"], json!({}));
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op("select", &json!({"actions":["a"],"bogus":1})).is_err());
    assert!(handle_op(
        "update",
        &json!({"updates":[{"action_id":"a","reward":1.0,"bogus":1}]})
    )
    .is_err());
    assert!(
        handle_op("select", &json!({"actions":["a"],"epsilonn":0.5})).is_err(),
        "typo epsilon"
    );
    assert!(handle_op("select", &json!([1])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"policy":"oops"}))
            .unwrap_err()
            .code,
        "not_found"
    );
}
#[test]
fn padded_identities() {
    assert!(handle_op("select", &json!({"actions":[" a","b"]})).is_err());
    assert!(handle_op(
        "update",
        &json!({"updates":[{"action_id":"a ","reward":1.0}]})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"actions":["a"],"policy":{" a":[1.0,1.0]}})
    )
    .is_err());
    assert!(handle_op("select", &json!({"actions":["a"],"context":{" x":1.0}})).is_err());
}
#[test]
fn policy_consistency() {
    // Nonzero total with zero pulls silently reported reward 0.
    assert!(handle_op("select", &json!({"actions":["a"],"policy":{"a":[5.0,0.0]}})).is_err());
    assert!(
        handle_op("select", &json!({"actions":["a"],"policy":{"a":[1.0,1.5]}})).is_err(),
        "fractional n"
    );
    assert!(
        handle_op(
            "select",
            &json!({"actions":["a"],"policy":{"a":[1.0,1e308]}})
        )
        .is_err(),
        "absurd n"
    );
}
#[test]
fn negative_zero_normalized() {
    let v = handle_op(
        "update",
        &json!({"updates":[{"action_id":"a","reward":-0.0}]}),
    )
    .unwrap();
    assert!(
        v["policy"]["a"][0].as_f64().unwrap().is_sign_positive(),
        "-0.0 total"
    );
    assert!(
        v["rewards"]["a"].as_f64().unwrap().is_sign_positive(),
        "-0.0 reward"
    );
    let v = handle_op(
        "select",
        &json!({"actions":["a"],"policy":{"a":[-0.0,1.0]}}),
    )
    .unwrap();
    assert!(v["expected_reward"].as_f64().unwrap().is_sign_positive());
}
#[test]
fn unbounded_inputs_capped() {
    let many: Vec<_> = (0..100_001)
        .map(|i| json!({"action_id":format!("a{i}"),"reward":1.0}))
        .collect();
    assert!(handle_op("update", &json!({"updates":many})).is_err());
    let actions: Vec<String> = (0..100_001).map(|i| format!("a{i}")).collect();
    assert!(handle_op("select", &json!({"actions":actions})).is_err());
    let mut policy = serde_json::Map::new();
    for i in 0..100_001 {
        policy.insert(format!("a{i}"), json!([0.0, 0.0]));
    }
    assert!(handle_op("select", &json!({"actions":["a0"],"policy":policy})).is_err());
    let mut ctx = serde_json::Map::new();
    for i in 0..100_001 {
        ctx.insert(format!("k{i}"), json!(1.0));
    }
    assert!(handle_op("select", &json!({"actions":["a"],"context":ctx})).is_err());
}
