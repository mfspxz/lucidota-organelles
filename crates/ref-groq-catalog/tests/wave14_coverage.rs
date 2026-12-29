use ref_groq_catalog::handle_op;
use serde_json::json;
fn ids(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect()
}
#[test]
fn price_table_exact() {
    let out = handle_op("price_table", &json!({})).unwrap();
    let price = out["price"].as_array().unwrap();
    assert_eq!(price.len(), 9);
    assert_eq!(
        price[0],
        json!({"id": "llama-3.1-8b-instant",
        "input_per_1m_usd": 0.05, "output_per_1m_usd": 0.08,
        "speed_tps": 560.0, "role": "cheap_default"})
    );
    assert_eq!(price[8]["id"], json!("openai/gpt-oss-safeguard-20b"));
    assert_eq!(price[6]["role"], json!("guard_only"));
}
#[test]
fn rank_all_exact() {
    let models: Vec<_> = [
        "llama-3.3-70b-versatile",
        "meta-llama/llama-prompt-guard-2-86m",
        "openai/gpt-oss-safeguard-20b",
        "qwen/qwen3-32b",
        "llama-3.1-8b-instant",
        "openai/gpt-oss-120b",
        "meta-llama/llama-prompt-guard-2-22m",
        "openai/gpt-oss-20b",
        "meta-llama/llama-4-scout-17b-16e-instruct",
    ]
    .iter()
    .map(|id| json!({"id": id}))
    .collect();
    let out = handle_op("rank", &json!({"models": models})).unwrap();
    assert_eq!(out["default_model"], json!("llama-3.1-8b-instant"));
    // Efficiency desc, guard_only last, 5333.33 tie in table order.
    assert_eq!(
        ids(&out["ranked_known"]),
        [
            "llama-3.1-8b-instant",
            "openai/gpt-oss-20b",
            "openai/gpt-oss-safeguard-20b",
            "meta-llama/llama-4-scout-17b-16e-instruct",
            "openai/gpt-oss-120b",
            "qwen/qwen3-32b",
            "llama-3.3-70b-versatile",
            "meta-llama/llama-prompt-guard-2-22m",
            "meta-llama/llama-prompt-guard-2-86m"
        ]
    );
    let eff: Vec<f64> = out["ranked_known"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["efficiency_score"].as_f64().unwrap())
        .collect();
    assert_eq!(
        eff,
        [8615.38, 5333.33, 5333.33, 3333.33, 1333.33, 909.09, 405.8, 33.33, 25.0]
    );
    assert_eq!(out["unknown_pricing_models"], json!([]));
}
#[test]
fn rank_default_and_unknown_exact() {
    let out = handle_op(
        "rank",
        &json!({"models": [
        {"id": "llama-3.3-70b-versatile"},
        {"id": "meta-llama/llama-prompt-guard-2-22m"},
        {"id": "zzz-unknown"}, {"id": "aaa-unknown"}]}),
    )
    .unwrap();
    assert_eq!(out["default_model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(
        ids(&out["ranked_known"]),
        [
            "llama-3.3-70b-versatile",
            "meta-llama/llama-prompt-guard-2-22m"
        ]
    );
    assert_eq!(
        out["unknown_pricing_models"],
        json!(["aaa-unknown", "zzz-unknown"])
    );
    let unknown_only = handle_op("rank", &json!({"models": [{"id": "nope"}]})).unwrap();
    assert_eq!(unknown_only["default_model"], json!(null));
    assert_eq!(unknown_only["ranked_known"], json!([]));
    let empty = handle_op("rank", &json!({"models": []})).unwrap();
    assert_eq!(empty["default_model"], json!(null));
    assert_eq!(empty["unknown_pricing_models"], json!([]));
}
#[test]
fn rank_guard_last_even_when_alone_with_cheap() {
    let out = handle_op(
        "rank",
        &json!({"models": [
        {"id": "meta-llama/llama-prompt-guard-2-22m"},
        {"id": "llama-3.3-70b-versatile"}]}),
    )
    .unwrap();
    assert_eq!(
        ids(&out["ranked_known"]),
        [
            "llama-3.3-70b-versatile",
            "meta-llama/llama-prompt-guard-2-22m"
        ]
    );
    assert_eq!(out["ranked_known"][1]["speed_tps"], json!(0.0));
}
#[test]
fn rank_malformed_models_rejected() {
    for bad in [
        json!({}),
        json!({"models": "x"}),
        json!({"models": [7]}),
        json!({"models": ["llama-3.1-8b-instant"]}),
        json!({"models": [{}]}),
        json!({"models": [{"id": 7}]}),
        json!({"models": [{"id": null}]}),
        json!({"models": [{"id": ""}]}),
    ] {
        assert!(handle_op("rank", &bad).is_err(), "{bad}");
    }
}
#[test]
fn rank_duplicate_ids_rejected() {
    assert!(handle_op(
        "rank",
        &json!({"models": [
        {"id": "llama-3.1-8b-instant"}, {"id": "llama-3.1-8b-instant"}]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"models": [
        {"id": "unknown"}, {"id": "unknown"}]})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
