use ref_compute_router::{handle_op, organelle};
use serde_json::json;

#[test]
fn valid_absent_defaults_preserved() {
    assert_eq!(
        handle_op("task_value", &json!({"extra": {}})).unwrap()["value"],
        json!(0.0)
    );
    assert_eq!(
        handle_op("priority", &json!({"extra": {}})).unwrap()["priority"],
        json!("P4")
    );
    assert_eq!(
        handle_op("strategy", &json!({"task": {}})).unwrap()["strategy"],
        json!("single")
    );
}

#[test]
fn defect_open_schemas_and_unbounded_echo() {
    let m = organelle().manifest();
    assert_eq!(m.contracts.len(), 5);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let huge = "x".repeat(100_000);
    let e = handle_op("task_value", &json!({"extra": {}, huge.clone(): 1})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
}

#[test]
fn defect_control_identities_and_unbounded_reasons() {
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": ["nvidia/a\u{1}b"]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"task": {}, "feasible": [{"key": "local/a"}],
        "infeasible": {"local/b": "r".repeat(100_000)}})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"task": {}, "feasible": [{"key": "local/a", "quality_note": "n".repeat(100_000)}]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"task": {}, "feasible": [{"key": "local/a"}],
        "budget_infeasible": {"local/a": "b\u{2}c"}})
    )
    .is_err());
}

#[test]
fn defect_total_char_budgets() {
    let keys: Vec<String> = (0..300)
        .map(|i| format!("local/{i:04}{}", "k".repeat(4000)))
        .collect();
    assert!(handle_op("compat", &json!({"task_class": "other", "feasible": keys})).is_err());
    let feasible: Vec<_> = (0..300)
        .map(|i| json!({"key": format!("local/{i:04}{}", "k".repeat(4000))}))
        .collect();
    assert!(handle_op("rank", &json!({"task": {}, "feasible": feasible})).is_err());
}

#[test]
fn defect_empty_feasible_masks_extra_mistypes() {
    let e = handle_op(
        "rank",
        &json!({"task": {"extra": {"value": "junk"}}, "feasible": []}),
    )
    .unwrap_err();
    assert!(e.message.contains("value"), "{}", e.message);
    let e = handle_op(
        "rank",
        &json!({"task": {"extra": {"priority": "P9"}}, "feasible": []}),
    )
    .unwrap_err();
    assert!(e.message.contains("priority"), "{}", e.message);
    let e = handle_op(
        "rank",
        &json!({"task": {"extra": {"characterizes": "junk"}}, "feasible": []}),
    )
    .unwrap_err();
    assert!(e.message.contains("characterizes"), "{}", e.message);
}

#[test]
fn guard_rank_deterministic_and_exclude_exact() {
    let input = json!({"task": {}, "feasible": [{"key": "local/b"}, {"key": "local/a"}, {"key": "local/c"}],
        "exclude": ["local/b"]});
    let a = handle_op("rank", &input).unwrap();
    let b = handle_op("rank", &input).unwrap();
    assert_eq!(a, b);
    assert_eq!(a["feasible_sources"], json!(["local/a", "local/c"]));
    assert!(a["infeasible"].get("local/b").is_some());
}
