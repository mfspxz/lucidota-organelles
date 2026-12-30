use ref_compute_router::handle_op;
use serde_json::json;
fn rank_base() -> serde_json::Value {
    json!({"task": {"task_class": "inference", "extra": {"value": 0.9}},
           "feasible": [{"key": "nvidia/a", "has_evidence": true, "quality": 0.9},
                        {"key": "local/b", "has_evidence": true, "quality": 0.5}]})
}

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("rank", &rank_base()).unwrap();
    assert_eq!(r["chosen_source"], json!("nvidia/a"));
    // Clamping of value preserved; string numeric value preserved.
    let r = handle_op("task_value", &json!({"extra": {"value": 2.5}})).unwrap();
    assert_eq!(r["value"], json!(1.0));
    let r = handle_op("task_value", &json!({"extra": {"value": "0.5"}})).unwrap();
    assert_eq!(r["value"], json!(0.5));
    // Unknown task_class keeps all feasible (pre-existing compat semantics).
    let r = handle_op(
        "compat",
        &json!({"task_class": "other_class", "feasible": ["x/a", "nvidia/b"]}),
    )
    .unwrap();
    assert_eq!(r["feasible"], json!(["x/a", "nvidia/b"]));
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op(
        "task_value",
        &json!({"extra": {"value": 0.5}, "extras": {}})
    )
    .is_err());
    // Typo'd extra key silently ignored (value fell back to 0).
    assert!(handle_op("task_value", &json!({"extra": {"valu": 0.5}})).is_err());
    assert!(handle_op(
        "strategy",
        &json!({"task": {"security_clas": "critical", "input_size": 99999, "extra": {}},
                "nvidia_feasible": false, "cheap_feasible": false})
    )
    .is_err());
    let mut inp = rank_base();
    inp["feasible"][0]["qualty"] = json!(0.1);
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["quota"] = json!({"utilisation": 0.1});
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["campaigns_valid"] = json!(true);
    assert!(handle_op("rank", &inp).is_err());
}

#[test]
fn padded_and_case_variant_identities_rejected() {
    // Padded task_class bypassed the code_execution restriction (fail-open).
    assert!(handle_op(
        "compat",
        &json!({"task_class": " code_execution ", "feasible": ["nvidia/a"]})
    )
    .is_err());
    assert!(handle_op(
        "compat",
        &json!({"task_class": "Code_Execution", "feasible": ["nvidia/a"]})
    )
    .is_err());
    // Padded/case-variant security_class silently not "high".
    for sc in [" critical", "Critical", "critica"] {
        assert!(
            handle_op(
                "strategy",
                &json!({"task": {"security_class": sc, "input_size": 99999, "extra": {}}})
            )
            .is_err(),
            "{sc}"
        );
    }
    assert!(handle_op(
        "strategy",
        &json!({"task": {"failure_cost": "extreme ", "input_size": 99999, "extra": {}}})
    )
    .is_err());
    // Padded feasible/exclude keys are distinct identities from canonical keys.
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": [" nvidia/a"]})
    )
    .is_err());
    let mut inp = rank_base();
    inp["exclude"] = json!([" nvidia/a"]);
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["feasible"][0]["key"] = json!("nvidia/a ");
    assert!(handle_op("rank", &inp).is_err());
    // Padded priority_minted_by / campaign / characterizes_source.
    assert!(handle_op(
        "priority",
        &json!({"extra": {"priority": "P0", "priority_minted_by": " governor"}})
    )
    .is_err());
    let mut inp = rank_base();
    inp["task"]["extra"]["campaign"] = json!(" camp1");
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["task"]["extra"]["characterizes"] = json!(["cell1"]);
    inp["task"]["extra"]["characterizes_source"] = json!(" nvidia/");
    assert!(handle_op("rank", &inp).is_err());
}

#[test]
fn shadowed_mistypes_validated() {
    // Explicit priority shadowed a mistyped value.
    assert!(handle_op(
        "priority",
        &json!({"extra": {"priority": "P3", "value": "high"}})
    )
    .is_err());
    // cross_check early-return shadowed a mistyped value.
    assert!(handle_op(
        "strategy",
        &json!({"task": {"extra": {"second_opinion": true, "value": "high"}},
                "nvidia_feasible": true})
    )
    .is_err());
    // Empty feasible early-return shadowed mistyped campaign_valid/quota.
    let mut inp = rank_base();
    inp["feasible"] = json!([]);
    inp["campaign_valid"] = json!("yes");
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["feasible"] = json!([]);
    inp["quota"] = json!({"utilization": "low"});
    assert!(handle_op("rank", &inp).is_err());
    // Blank/padded infeasible & budget keys and blank reasons.
    let mut inp = rank_base();
    inp["infeasible"] = json!({"": "reason"});
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["infeasible"] = json!({"local/b": "  "});
    assert!(handle_op("rank", &inp).is_err());
    let mut inp = rank_base();
    inp["budget_infeasible"] = json!({" nvidia/a": "over"});
    assert!(handle_op("rank", &inp).is_err());
}

#[test]
fn neg_zero_normalized() {
    let r = handle_op("task_value", &json!({"extra": {"value": -0.0}})).unwrap();
    assert_eq!(r["value"].to_string(), "0.0");
    let mut inp = rank_base();
    inp["feasible"][0]["quality"] = json!(-0.0);
    let r = handle_op("rank", &inp).unwrap();
    assert!(!r.to_string().contains("-0.0"), "{r}");
    // Padded numeric string value.
    assert!(handle_op("task_value", &json!({"extra": {"value": " 0.5"}})).is_err());
}

#[test]
fn unbounded_inputs_capped() {
    // 100001 feasible keys in compat.
    let feasible: Vec<_> = (0..100001).map(|i| json!(format!("x/{i}"))).collect();
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": feasible})
    )
    .is_err());
    // Overlong key.
    let long = "x".repeat(4097);
    assert!(handle_op(
        "compat",
        &json!({"task_class": "inference", "feasible": [long]})
    )
    .is_err());
}
