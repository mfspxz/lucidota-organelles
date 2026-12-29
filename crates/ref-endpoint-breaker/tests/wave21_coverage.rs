use ref_endpoint_breaker::handle_op;
use serde_json::json;

#[test]
fn record_exact() {
    let out = handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": 3, "failures": 1, "open": false},
        "event_at": "2026-12-29T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(out["failures"], json!(2));
    assert_eq!(out["open"], json!(false));
    assert_eq!(out["allow"], json!(true));
    assert_eq!(out["last_event_at"], json!("2026-12-29T00:00:00Z"));
    let out = handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": 3, "failures": 2}}),
    )
    .unwrap();
    assert_eq!(out["failures"], json!(3));
    assert_eq!(out["open"], json!(true));
    assert_eq!(out["allow"], json!(false));
    let out = handle_op(
        "record",
        &json!({"success": true,
        "breaker": {"failure_threshold": 3, "failures": 5, "open": true}}),
    )
    .unwrap();
    assert_eq!(out["failures"], json!(0));
    assert_eq!(out["open"], json!(false));
    // Default threshold 3 when absent everywhere.
    let out = handle_op(
        "record",
        &json!({"success": false, "breaker": {"failures": 2}}),
    )
    .unwrap();
    assert_eq!(out["failure_threshold"], json!(3));
    assert_eq!(out["open"], json!(true));
}

#[test]
fn pool_and_select_exact() {
    let out = handle_op(
        "pool_available",
        &json!({
        "endpoints": ["a", "b", "c"],
        "breakers": {"b": {"open": true}}}),
    )
    .unwrap();
    assert_eq!(out["available"], json!(["a", "c"]));
    let sel = |input: serde_json::Value| {
        handle_op("select", &input).unwrap()["selected"]["engine_id"].clone()
    };
    assert_eq!(
        sel(json!({"task_class": "synthesis"})),
        json!("gpu_q4_deepseek")
    );
    assert_eq!(
        sel(json!({"task_class": "semantic_stream"})),
        json!("cpu_fairyfuse_ternary")
    );
    assert_eq!(sel(json!({"require_vram": true})), json!("gpu_q4_deepseek"));
    assert_eq!(
        sel(json!({"prefer_cpu": true, "task_class": "synthesis"})),
        json!("cpu_fairyfuse_ternary")
    );
    // GPU open: synthesis falls back to CPU; both open: error.
    assert_eq!(
        sel(json!({"task_class": "synthesis",
        "breakers": {"gpu_q4_deepseek": {"open": true}}})),
        json!("cpu_fairyfuse_ternary")
    );
    assert!(handle_op(
        "select",
        &json!({"breakers": {
        "gpu_q4_deepseek": {"open": true},
        "cpu_fairyfuse_ternary": {"open": true}}})
    )
    .is_err());
    // Record-then-select composition: third failure opens the GPU.
    let out = handle_op(
        "select",
        &json!({"task_class": "synthesis",
        "breakers": {"gpu_q4_deepseek": {"failure_threshold": 3, "failures": 2}},
        "record": {"engine_id": "gpu_q4_deepseek", "success": false}}),
    )
    .unwrap();
    assert_eq!(out["selected"]["engine_id"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(out["breakers"]["gpu_q4_deepseek"]["open"], json!(true));
}

#[test]
fn plan_exact() {
    let out = handle_op(
        "plan",
        &json!({"generated_at": "t0",
        "breakers": {"gpu_q4_deepseek": {"failure_threshold": 3, "failures": 3, "open": true,
            "last_event_at": "t1"}}}),
    )
    .unwrap();
    assert_eq!(out["available"], json!(["cpu_fairyfuse_ternary"]));
    assert_eq!(out["breakers"]["gpu_q4_deepseek"]["open"], json!(true));
    assert_eq!(
        out["breakers"]["cpu_fairyfuse_ternary"]["failure_threshold"],
        json!(3)
    );
    assert_eq!(out["outbound_state"], json!("draft_only"));
}

#[test]
fn breaker_mistypes_rejected_not_fail_open() {
    // open:"true" read as closed — an open breaker silently re-entered
    // the pool. Mistyped threshold/failures silently reset to 3/0.
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"open": "true"}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": "3"}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failures": "2"}})
    )
    .is_err());
    assert!(handle_op("record", &json!({"success": false, "breaker": "x"})).is_err());
    assert!(handle_op(
        "pool_available",
        &json!({"endpoints": ["a"],
        "breakers": {"a": {"open": "true"}}})
    )
    .is_err());
    assert!(handle_op(
        "pool_available",
        &json!({"endpoints": ["a"],
        "breakers": "x"})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({
        "breakers": {"gpu_q4_deepseek": {"open": "true"}}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"last_event_at": 7}})
    )
    .is_err());
    assert!(handle_op("record", &json!({"success": false, "event_at": 7})).is_err());
}

#[test]
fn breaker_ranges_rejected() {
    // threshold<=0 opened on first failure by accident; negative
    // failures needed threshold+|failures| failures to ever open;
    // failures=i64::MAX overflowed on increment.
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": 0, "failures": 0}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": -1, "failures": 0}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": 3, "failures": -5}})
    )
    .is_err());
    assert!(handle_op(
        "record",
        &json!({"success": false,
        "breaker": {"failure_threshold": 3, "failures": i64::MAX}})
    )
    .is_err());
    assert!(handle_op("record", &json!({"success": "yes"})).is_err());
    assert!(handle_op("pool_available", &json!({"endpoints": ["a", "a"]})).is_err());
    assert!(handle_op("pool_available", &json!({"endpoints": [""]})).is_err());
}

#[test]
fn select_mistypes_rejected() {
    assert!(handle_op("select", &json!({"task_class": 7})).is_err());
    assert!(handle_op("select", &json!({"require_vram": "yes"})).is_err());
    assert!(handle_op("select", &json!({"prefer_cpu": "yes"})).is_err());
    assert!(handle_op("plan", &json!({"generated_at": 7})).is_err());
    // Mistyped record.success recorded a failure; unknown engine_id
    // created a phantom breaker and selected anyway.
    assert!(handle_op(
        "select",
        &json!({
        "record": {"engine_id": "gpu_q4_deepseek", "success": "yes"}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({
        "record": {"engine_id": "nope", "success": false}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"breakers": "x",
        "record": {"engine_id": "gpu_q4_deepseek", "success": false}})
    )
    .is_err());
}
