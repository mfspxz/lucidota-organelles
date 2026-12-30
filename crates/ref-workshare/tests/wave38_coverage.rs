use ref_workshare::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"total_units": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd target must not silently fall back to 90.
    assert!(handle_op(
        "allocate",
        &json!({"total_units": 100, "deterministic_target_pc": 50})
    )
    .is_err());
    assert!(handle_op(
        "savings",
        &json!({"total_units": 100, "deterministic_target_pc": 50})
    )
    .is_err());
    assert!(handle_op("allocate", &json!({"total_units": 100, "extra": 1})).is_err());
    assert!(handle_op("allocate", &json!([1])).is_err());
    assert!(handle_op("savings", &json!("x")).is_err());
}

#[test]
fn caps_enforced() {
    let groups: Vec<_> = (0..100_001).map(|i| format!("g{i}")).collect();
    assert!(handle_op("allocate", &json!({"total_units": 100, "groups": groups})).is_err());
    let groups: Vec<_> = (0..100_001).map(|i| format!("g{i}")).collect();
    assert!(handle_op("savings", &json!({"total_units": 100, "groups": groups})).is_err());
}

#[test]
fn whitespace_group_names_rejected() {
    assert!(handle_op("allocate", &json!({"total_units": 100, "groups": [" "]})).is_err());
    assert!(handle_op(
        "allocate",
        &json!({"total_units": 100, "groups": ["a", "  "]})
    )
    .is_err());
    assert!(handle_op("savings", &json!({"total_units": 100, "groups": ["\t"]})).is_err());
}

#[test]
fn exact_values() {
    let out = handle_op(
        "allocate",
        &json!({"total_units": 1000, "deterministic_target_pct": 90,
        "groups": ["a", "b"]}),
    )
    .unwrap();
    assert_eq!(out["deterministic_units"], json!(900.0));
    assert_eq!(out["llm_units"], json!(100.0));
    assert_eq!(out["lanes"][0]["llm_units"], json!(50.0));
    assert_eq!(out["lanes"][0]["llm_share_pct"], json!(50.0));
    assert_eq!(out["jzloads"].as_array().unwrap().len(), 4);
    // Target bounds are inclusive.
    let out = handle_op(
        "allocate",
        &json!({"total_units": 10, "deterministic_target_pct": 100, "groups": ["a"]}),
    )
    .unwrap();
    assert_eq!(out["llm_units"], json!(0.0));
    let out = handle_op(
        "allocate",
        &json!({"total_units": 10, "deterministic_target_pct": 0, "groups": ["a"]}),
    )
    .unwrap();
    assert_eq!(out["deterministic_units"], json!(0.0));
    assert_eq!(out["llm_units"], json!(10.0));
    let out = handle_op(
        "savings",
        &json!({"total_units": 1000, "deterministic_target_pct": 90,
        "groups": ["a", "b"]}),
    )
    .unwrap();
    assert_eq!(out["planned_llm_units"], json!(100.0));
    assert_eq!(out["token_savings_pct"], json!(90.0));
    assert_eq!(out["per_group_llm_units"], json!({"a": 50.0, "b": 50.0}));
}

#[test]
fn defaults_preserved() {
    // Absent target=90, absent groups = the four default groups.
    let out = handle_op("allocate", &json!({"total_units": 400})).unwrap();
    assert_eq!(out["deterministic_target_pct"], json!(90.0));
    assert_eq!(out["deterministic_units"], json!(360.0));
    assert_eq!(out["llm_units"], json!(40.0));
    assert_eq!(out["lanes"].as_array().unwrap().len(), 4);
    assert_eq!(out["lanes"][0]["group"], json!("codex"));
    assert_eq!(out["lanes"][0]["llm_units"], json!(10.0));
    let out = handle_op("savings", &json!({"total_units": 400})).unwrap();
    assert_eq!(out["token_savings_pct"], json!(90.0));
}
