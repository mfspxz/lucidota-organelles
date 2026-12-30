use ref_bandit::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // Absent policy/algorithm/epsilon/seed/context defaults (linucb).
    let v = handle_op("select", &json!({"actions":["a","b"]})).unwrap();
    assert_eq!(v["action_id"], "a");
    assert_eq!(v["algorithm"], "linucb");
    // Genuine total overflow still rejected.
    assert!(handle_op(
        "update",
        &json!({"policy":{"a":[1e308,1.0]},
        "updates":[{"action_id":"a","reward":1e308}]})
    )
    .is_err());
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "update" => &["policy", "updates"],
            "select" => &[
                "policy",
                "actions",
                "algorithm",
                "epsilon",
                "seed",
                "context",
            ],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo80() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "update",
        &json!({"updates":[{"action_id":"a","reward":big}]})
    )
    .is_err());
    assert!(handle_op("select", &json!({"actions":["a"],"policy":{"a":[big,1.0]}})).is_err());
    assert!(handle_op("select", &json!({"actions":["a"],"context":{"u":big}})).is_err());
    let mut i = json!({"actions":["a"]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("select", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_and_identity80() {
    // Mistyped optional epsilon masked by malformed actions.
    let e = handle_op("select", &json!({"actions":"x","epsilon":"0.1"})).unwrap_err();
    assert!(e.message.contains("epsilon"), "{}", e.message);
    // Identities unbounded / control characters accepted.
    let long = "a".repeat(5000);
    assert!(handle_op("select", &json!({"actions":[long]})).is_err());
    assert!(handle_op("select", &json!({"actions":["a\u{1}b"]})).is_err());
    assert!(handle_op(
        "update",
        &json!({"updates":[{"action_id":"a\u{1}b","reward":1}]})
    )
    .is_err());
    // No total identity budget: 300 actions x 4000 chars.
    let acts: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "a".repeat(3996)))
        .collect();
    assert!(handle_op("select", &json!({"actions":acts})).is_err());
}
#[test]
fn overflow_ordering80() {
    // Both scores overflow to inf; first-max tie picked the smaller reward.
    let v = handle_op(
        "select",
        &json!({"actions":["b","a"],
        "policy":{"b":[1.78e308,1.0],"a":[1.79e308,1.0]},
        "context":{"u":1e308}}),
    )
    .unwrap();
    assert_eq!(v["action_id"], "a");
}
#[test]
fn guard_property80() {
    let v = handle_op(
        "update",
        &json!({"updates":[
        {"action_id":"a","reward":2},{"action_id":"a","reward":4}]}),
    )
    .unwrap();
    assert_eq!(v["rewards"]["a"], json!(3.0));
    let v = handle_op("select", &json!({"actions":["a","b","c","d"]})).unwrap();
    assert_eq!(v["propensity"], json!(0.25));
}
