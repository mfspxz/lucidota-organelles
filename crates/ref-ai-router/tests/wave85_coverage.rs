use ref_ai_router::{handle_op, organelle};
use serde_json::json;

#[test]
fn valid_absent_defaults_preserved() {
    let out = handle_op(
        "select_nvidia",
        &json!({"messages": [{"role": "user", "content": "hi"}], "max_tokens": 512}),
    )
    .unwrap();
    assert_eq!(out["model"], json!("nvidia/nemotron-3.5-bolt-e4b"));
    let out = handle_op("timeout", &json!({"model": "unknown/model"})).unwrap();
    assert_eq!(out["timeout_ms"], json!(20000));
}

#[test]
fn defect_manifest_missing_op_open_schemas_unbounded_echo() {
    let m = organelle().manifest();
    let ops: Vec<&str> = m.contracts.iter().map(|c| c.op.as_str()).collect();
    assert!(ops.contains(&"order_models"), "{ops:?}");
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
    let e = handle_op("timeout", &json!({"model": "a/b", huge.clone(): 1})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
}

#[test]
fn defect_control_and_unbounded_identities() {
    assert!(handle_op("timeout", &json!({"model": "a\u{1}b"})).is_err());
    assert!(handle_op("timeout", &json!({"model": "m".repeat(100_000)})).is_err());
    assert!(handle_op("order_models", &json!({"lane": "l\u{2}", "models": ["a"]})).is_err());
    // URL strictness: leading-zero port and control char in path.
    for url in [
        "https://example.com:0443/x",
        "https://example.com/a\u{1}b",
        "https://example.com/a\\b",
    ] {
        let out = handle_op(
            "validate_kv_lane",
            &json!({"kv": {"name": "lane1", "baseUrl": url}}),
        )
        .unwrap();
        assert_eq!(out["ok"], json!(false), "{url:?}");
    }
}

#[test]
fn defect_efficiency_mean_intermediate_overflow() {
    let stats = json!({"latN": 1, "ok": 1, "fail": 0, "tokTotal": 1e308, "latTotalMs": 1000});
    let out = handle_op(
        "efficiency",
        &json!({"lanes": [
            {"name": "a", "stats": stats.clone()},
            {"name": "b", "stats": stats},
            {"name": "c"}
        ]}),
    )
    .unwrap();
    let names: Vec<&str> = out["ordered"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
}

#[test]
fn defect_budgets_duplicates_and_masked_state() {
    let models: Vec<String> = (0..300)
        .map(|i| format!("m{i:04}{}", "k".repeat(4000)))
        .collect();
    assert!(handle_op("order_models", &json!({"lane": "l", "models": models})).is_err());
    assert!(handle_op(
        "order_models",
        &json!({"lane": "l", "models": ["a"],
        "cooldown": ["l::a", "l::a"]})
    )
    .is_err());
    // Unknown pace name masked mistyped state contents.
    assert!(handle_op(
        "pace",
        &json!({"name": "other", "now_ms": 1000,
        "state": {"tokens": "junk", "updated": 0}})
    )
    .is_err());
}

#[test]
fn guard_week_start_is_monday() {
    // 2026-12-30 (Wed) -> Monday 2026-12-28 UTC.
    let ts = 1_798_675_200_000i64; // 2026-12-30T12:00:00Z approx, checked below by weekday math
    let out = handle_op("week_start", &json!({"ts_ms": ts})).unwrap();
    let start = out["week_start_ms"].as_i64().unwrap();
    assert_eq!(start % 86_400_000, 0);
    assert!(start <= ts && ts - start < 7 * 86_400_000);
    // Day 0 (Thu) offset: (days + 4) % 7 == 1 for Monday.
    assert_eq!((start / 86_400_000 + 4).rem_euclid(7), 1);
}
