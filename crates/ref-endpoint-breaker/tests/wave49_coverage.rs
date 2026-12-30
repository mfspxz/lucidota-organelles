use ref_endpoint_breaker::handle_op;
use serde_json::json;
#[test]
fn valid_defaults_preserved() {
    let v = handle_op("select", &json!({})).unwrap();
    assert_eq!(v["selected"]["engine_id"], "cpu_fairyfuse_ternary");
    let v = handle_op("record", &json!({"success":true})).unwrap();
    assert_eq!(v["failures"], 0);
    assert_eq!(v["allow"], true);
    let v = handle_op("pool_available", &json!({"endpoints":[]})).unwrap();
    assert_eq!(v["available"], json!([]));
    let v = handle_op("plan", &json!({})).unwrap();
    assert_eq!(v["generated_at"], "");
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op("record", &json!({"success":true,"bogus":1})).is_err());
    // Typo'd breaker field silently ignored (fail-open).
    assert!(handle_op(
        "record",
        &json!({"success":false,
        "breaker":{"openn":true,"failures":9}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"record":
        {"engine_id":"cpu_fairyfuse_ternary","success":false,"bogus":1}})
    )
    .is_err());
    // generated_at only belongs to plan; task_class only to select.
    assert!(handle_op("select", &json!({"generated_at":"t"})).is_err());
    assert!(handle_op("plan", &json!({"task_class":"synthesis"})).is_err());
    assert!(handle_op("select", &json!([1])).is_err(), "non-object");
    assert_eq!(
        handle_op("selectt", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn padded_and_unknown_breaker_identities() {
    assert!(handle_op("pool_available", &json!({"endpoints":[" a"]})).is_err());
    // Breaker state for unknown engines silently ignored in select/plan.
    assert!(handle_op("select", &json!({"breakers":{"bogus":{"open":true}}})).is_err());
    assert!(handle_op("plan", &json!({"breakers":{"bogus":{"open":true}}})).is_err());
    assert!(handle_op(
        "pool_available",
        &json!({"endpoints":["a"],
        "breakers":{"b":{"open":true}}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"breakers":
        {" cpu_fairyfuse_ternary":{"open":true}}})
    )
    .is_err());
}
#[test]
fn unknown_task_class_not_silently_cpu() {
    assert!(handle_op("select", &json!({"task_class":"synthessis"})).is_err());
    assert!(handle_op("select", &json!({"task_class":""})).is_err());
    assert!(handle_op("select", &json!({"task_class":" synthesis"})).is_err());
    let v = handle_op("select", &json!({"task_class":"synthesis"})).unwrap();
    assert_eq!(v["selected"]["engine_id"], "gpu_q4_deepseek");
}
#[test]
fn unbounded_inputs_capped() {
    let eps: Vec<String> = (0..100_001).map(|i| format!("e{i}")).collect();
    assert!(handle_op("pool_available", &json!({"endpoints":eps})).is_err());
    let mut breakers = serde_json::Map::new();
    for i in 0..100_001 {
        breakers.insert(format!("e{i}"), json!({"open":false}));
    }
    assert!(handle_op(
        "pool_available",
        &json!({"endpoints":["a"],"breakers":breakers})
    )
    .is_err());
    assert!(handle_op(
        "pool_available",
        &json!({"endpoints":["a".repeat(1_000_001)]})
    )
    .is_err());
}
#[test]
fn padded_timestamps_rejected() {
    assert!(handle_op("record", &json!({"success":true,"event_at":" t"})).is_err());
    assert!(handle_op("plan", &json!({"generated_at":" t"})).is_err());
    assert!(handle_op(
        "record",
        &json!({"success":true,
        "breaker":{"last_event_at":" t"}})
    )
    .is_err());
}
