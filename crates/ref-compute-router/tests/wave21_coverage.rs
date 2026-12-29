use ref_compute_router::handle_op;
use serde_json::json;

#[test]
fn task_value_and_priority_exact() {
    let v = |e: serde_json::Value| {
        handle_op("task_value", &json!({"extra": e})).unwrap()["value"].clone()
    };
    assert_eq!(v(json!({"value": 0.5})), json!(0.5));
    assert_eq!(v(json!({"value": 2})), json!(1.0)); // sanitized clamp by design
    assert_eq!(v(json!({"value": -1})), json!(0.0));
    assert_eq!(v(json!({"value": "0.25"})), json!(0.25));
    assert_eq!(v(json!({})), json!(0.0));
    let p = |e: serde_json::Value| {
        handle_op("priority", &json!({"extra": e})).unwrap()["priority"].clone()
    };
    assert_eq!(p(json!({"value": 0.8})), json!("P1"));
    assert_eq!(p(json!({"value": 0.5})), json!("P2"));
    assert_eq!(p(json!({"value": 0.3})), json!("P3"));
    assert_eq!(p(json!({"value": 0.29})), json!("P4"));
    // Minting guard: P0/P1 only from governor, else demoted to P2.
    assert_eq!(p(json!({"priority": "P0"})), json!("P2"));
    assert_eq!(
        p(json!({"priority": "P0", "priority_minted_by": "governor"})),
        json!("P0")
    );
    assert_eq!(p(json!({"priority": "P5", "value": 0.9})), json!("P5"));
}

#[test]
fn strategy_exact() {
    let s = |t: serde_json::Value, n: bool, c: bool| {
        handle_op(
            "strategy",
            &json!({"task": t, "nvidia_feasible": n, "cheap_feasible": c}),
        )
        .unwrap()["strategy"]
            .clone()
    };
    assert_eq!(
        s(json!({"extra": {"second_opinion": true}}), true, false),
        json!("cross_check")
    );
    assert_eq!(
        s(
            json!({"security_class": "critical", "input_size": 50001, "extra": {}}),
            false,
            false
        ),
        json!("war_room")
    );
    assert_eq!(
        s(
            json!({"security_class": "critical", "input_size": 50000, "extra": {}}),
            false,
            false
        ),
        json!("single")
    );
    assert_eq!(
        s(json!({"extra": {"value": 0.3}}), true, true),
        json!("cascade")
    );
    assert_eq!(
        s(json!({"extra": {"value": 0.29}}), true, true),
        json!("single")
    );
}

#[test]
fn compat_and_rank_exact() {
    let out = handle_op(
        "compat",
        &json!({"task_class": "code_execution",
        "feasible": ["local/a", "nvidia/b", "local/lucidota-agent"]}),
    )
    .unwrap();
    assert_eq!(out["feasible"], json!(["local/a", "local/lucidota-agent"]));
    assert_eq!(
        out["infeasible"]["nvidia/b"],
        json!("task-class incompatible: code_execution")
    );
    let rank = |value: f64| {
        handle_op(
            "rank",
            &json!({
        "task": {"task_class": "inference", "extra": {"value": value}},
        "feasible": [
            {"key": "nvidia/a", "has_evidence": true, "quality": 0.9, "quality_note": "measured"},
            {"key": "local/lucidota-agent", "has_evidence": true, "quality": 0.5}]}),
        )
        .unwrap()
    };
    let hi = rank(0.9);
    assert_eq!(hi["chosen_source"], json!("nvidia/a"));
    assert_eq!(hi["strategy"], json!("cascade"));
    assert_eq!(hi["predicted_success"], json!(0.9));
    // Scarce-trivia gate: value < 0.3 reserves nvidia/.
    let lo = rank(0.1);
    assert_eq!(lo["chosen_source"], json!("local/lucidota-agent"));
    assert!(lo["infeasible"]["nvidia/a"]
        .as_str()
        .unwrap()
        .contains("STRATEGIC_RESOURCE_RESERVED"));
}

#[test]
fn mistyped_required_fields_rejected_not_defaulted() {
    // extra is manifest-required; mistyped extra/value must not silently
    // become value 0.0 / P4 / scarce-gated.
    assert!(handle_op("task_value", &json!({})).is_err());
    assert!(handle_op("task_value", &json!({"extra": "x"})).is_err());
    assert!(handle_op("task_value", &json!({"extra": {"value": true}})).is_err());
    assert!(handle_op("task_value", &json!({"extra": {"value": "high"}})).is_err());
    assert!(handle_op("task_value", &json!({"extra": {"value": "inf"}})).is_err());
    assert!(handle_op(
        "priority",
        &json!({"extra": {"priority": "P9", "value": 0.9}})
    )
    .is_err());
    assert!(handle_op("priority", &json!({"extra": {"priority": 0}})).is_err());
    assert!(handle_op("priority", &json!({"extra": {"priority_minted_by": 7}})).is_err());
}

#[test]
fn mistyped_strategy_and_compat_rejected_not_fail_open() {
    // Mistyped task_class must not bypass the code_execution restriction
    // by falling through to "allow everything".
    assert!(handle_op(
        "compat",
        &json!({"task_class": 7, "feasible": ["nvidia/b"]})
    )
    .is_err());
    assert!(handle_op("compat", &json!({"feasible": ["nvidia/b"]})).is_err());
    assert!(handle_op("compat", &json!({"task_class": "  ", "feasible": []})).is_err());
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": ["nvidia/a", "nvidia/a"]})
    )
    .is_err());
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": [""]})
    )
    .is_err());
    assert!(handle_op("strategy", &json!({"task": "x"})).is_err());
    assert!(handle_op("strategy", &json!({"task": {"security_class": 7}})).is_err());
    assert!(handle_op("strategy", &json!({"task": {"input_size": 60000.0}})).is_err());
    assert!(handle_op("strategy", &json!({"task": {"input_size": -1}})).is_err());
    assert!(handle_op(
        "strategy",
        &json!({"task": {"extra": {"second_opinion": "true"}}})
    )
    .is_err());
    assert!(handle_op("strategy", &json!({"task": {}, "nvidia_feasible": "yes"})).is_err());
}

#[test]
fn mistyped_rank_rejected_not_laundered() {
    let base = |patch: serde_json::Value| {
        let mut input = json!({"task": {"task_class": "inference", "extra": {"value": 0.9}},
            "feasible": [{"key": "nvidia/a", "has_evidence": true, "quality": 0.9}]});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        handle_op("rank", &input)
    };
    assert!(base(json!({})).is_ok());
    // Mistyped exclude must not silently drop FALLBACK_EXCLUDED.
    assert!(base(json!({"exclude": "nvidia/a"})).is_err());
    assert!(base(json!({"exclude": [7]})).is_err());
    assert!(base(json!({"feasible": [{"has_evidence": true, "quality": 0.9}]})).is_err());
    assert!(
        base(json!({"feasible": [{"key": "", "has_evidence": true, "quality": 0.9}]})).is_err()
    );
    assert!(base(json!({"feasible": [
        {"key": "nvidia/a", "has_evidence": true, "quality": 0.9},
        {"key": "nvidia/a", "has_evidence": true, "quality": 0.1}]}))
    .is_err());
    // quality outside [0,1] must not become predicted_success 5.
    assert!(
        base(json!({"feasible": [{"key": "nvidia/a", "has_evidence": true, "quality": 5}]}))
            .is_err()
    );
    assert!(base(
        json!({"feasible": [{"key": "nvidia/a", "has_evidence": "yes", "quality": 0.9}]})
    )
    .is_err());
    assert!(base(json!({"quota": {"utilization": -1}})).is_err());
    assert!(base(json!({"quota": {"utilization": "low"}})).is_err());
    assert!(base(json!({"campaign_valid": "yes"})).is_err());
    assert!(base(json!({"infeasible": []})).is_err());
    assert!(base(json!({"budget_infeasible": {"nvidia/a": 7}})).is_err());
    assert!(handle_op(
        "rank",
        &json!({"task": {"task_class": "inference",
        "extra": {"value": 0.9, "characterizes": "cell", "characterizes_source": "nvidia/"}},
        "feasible": [{"key": "nvidia/a", "has_evidence": true, "quality": 0.9}]})
    )
    .is_err());
}
