use ref_endpoint_breaker::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved81() {
    let v = handle_op("record", &json!({"success": false})).unwrap();
    assert_eq!(v["failure_threshold"], 3);
    assert_eq!(v["failures"], 1);
    assert_eq!(v["last_event_at"], "");
    let v = handle_op("select", &json!({})).unwrap();
    assert_eq!(v["selected"]["engine_id"], "cpu_fairyfuse_ternary");
    let v = handle_op("pool_available", &json!({"endpoints": []})).unwrap();
    assert_eq!(v["available"], json!([]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "record" => &["success", "breaker", "failure_threshold", "event_at"],
            "pool_available" => &["endpoints", "breakers", "failure_threshold"],
            "select" => &[
                "breakers",
                "failure_threshold",
                "event_at",
                "record",
                "task_class",
                "require_vram",
                "prefer_cpu",
            ],
            "plan" => &[
                "breakers",
                "failure_threshold",
                "event_at",
                "record",
                "generated_at",
            ],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let mut i = json!({"success": true});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("record", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(
        handle_op("select", &json!({"task_class": "z".repeat(5000)}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(
        handle_op(
            "pool_available",
            &json!({"endpoints": ["a"], "breakers": {"z".repeat(5000): {}}})
        )
        .unwrap_err()
        .message
        .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first81() {
    // Mistyped optionals were masked by malformed required/state fields.
    let e = handle_op(
        "select",
        &json!({"task_class": 7, "breakers": {"nope": {}}}),
    )
    .unwrap_err();
    assert!(e.message.contains("task_class"), "{}", e.message);
    let e = handle_op(
        "select",
        &json!({"require_vram": "yes", "breakers": {"nope": {}}}),
    )
    .unwrap_err();
    assert!(e.message.contains("require_vram"), "{}", e.message);
    let e = handle_op(
        "plan",
        &json!({"generated_at": 7, "breakers": {"nope": {}}}),
    )
    .unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
    let e = handle_op(
        "pool_available",
        &json!({"endpoints": ["a", "a"], "failure_threshold": "3"}),
    )
    .unwrap_err();
    assert!(e.message.contains("failure_threshold"), "{}", e.message);
    let e = handle_op(
        "record",
        &json!({"success": false, "event_at": 7, "breaker": "x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("event_at"), "{}", e.message);
}
#[test]
fn identity_and_timestamp_budgets81() {
    assert!(handle_op("pool_available", &json!({"endpoints": ["a".repeat(4097)]})).is_err());
    assert!(handle_op("pool_available", &json!({"endpoints": ["a\u{1}b"]})).is_err());
    let many: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "a".repeat(3996)))
        .collect();
    assert!(handle_op("pool_available", &json!({"endpoints": many})).is_err());
    assert!(handle_op(
        "record",
        &json!({"success": true, "event_at": "t".repeat(4097)})
    )
    .is_err());
    assert!(handle_op("record", &json!({"success": true, "event_at": "2026\u{1}"})).is_err());
    assert!(handle_op(
        "record",
        &json!({"success": true, "breaker": {"last_event_at": "t".repeat(4097)}})
    )
    .is_err());
}
#[test]
fn inconsistent_breaker_not_fail_open81() {
    // failures at/over threshold with open absent/false was available.
    let v = handle_op(
        "pool_available",
        &json!({"endpoints": ["a"], "breakers": {"a": {"failure_threshold": 3, "failures": 3}}}),
    )
    .unwrap();
    assert_eq!(v["available"], json!([]));
    let v = handle_op(
        "select",
        &json!({"breakers": {"cpu_fairyfuse_ternary": {"failure_threshold": 2, "failures": 5, "open": false}}}),
    )
    .unwrap();
    assert_eq!(v["selected"]["engine_id"], "gpu_q4_deepseek");
    // Declared CPU capability context_reaper was rejected as unknown.
    let v = handle_op("select", &json!({"task_class": "context_reaper"})).unwrap();
    assert_eq!(v["selected"]["engine_id"], "cpu_fairyfuse_ternary");
    // Record-success recovery from such a state still works.
    let v = handle_op(
        "record",
        &json!({"success": true, "breaker": {"failure_threshold": 3, "failures": 9}}),
    )
    .unwrap();
    assert_eq!(v["failures"], 0);
    assert_eq!(v["open"], false);
}
#[test]
fn guard_defaults_and_empty81() {
    let v = handle_op("plan", &json!({})).unwrap();
    assert_eq!(v["generated_at"], "");
    assert_eq!(
        v["available"],
        json!(["cpu_fairyfuse_ternary", "gpu_q4_deepseek"])
    );
    let v = handle_op(
        "record",
        &json!({"success": true, "breaker": {"open": true, "allow": false, "failures": 5}}),
    )
    .unwrap();
    assert_eq!(v["allow"], true);
}
