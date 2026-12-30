use ref_groq_catalog::handle_op;
use serde_json::json;

#[test]
fn rank_efficiency_exact() {
    let out = handle_op(
        "rank",
        &json!({"models": [
            {"id": "llama-3.1-8b-instant"},
            {"id": "meta-llama/llama-prompt-guard-2-22m"}
        ]}),
    )
    .unwrap();
    // 560 / ((0.05+0.08)/2) = 8615.3846... -> CPython round2 8615.38
    assert_eq!(out["ranked_known"][0]["efficiency_score"], json!(8615.38));
    assert_eq!(out["ranked_known"][1]["role"], json!("guard_only"));
    assert_eq!(out["default_model"], json!("llama-3.1-8b-instant"));
    assert_eq!(out["unknown_pricing_models"], json!([]));
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("rank", &json!({"models": [], "model": []})).is_err());
    assert!(handle_op("price_table", &json!({"verbose": true})).is_err());
    assert!(handle_op("rank", &json!([])).is_err());
}

#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("rankk", &json!({})).unwrap_err().code,
        "not_found"
    );
}

#[test]
fn padded_ids_normalized() {
    let out = handle_op(
        "rank",
        &json!({"models": [{"id": " llama-3.1-8b-instant "}]}),
    )
    .unwrap();
    assert_eq!(out["default_model"], json!("llama-3.1-8b-instant"));
    assert_eq!(out["unknown_pricing_models"], json!([]));
    assert!(handle_op(
        "rank",
        &json!({"models": [
            {"id": "llama-3.1-8b-instant"}, {"id": " llama-3.1-8b-instant "}
        ]})
    )
    .is_err());
    assert!(handle_op("rank", &json!({"models": [{"id": "  "}]})).is_err());
}

#[test]
fn models_input_capped() {
    let models: Vec<_> = (0..100_001)
        .map(|i| json!({"id": format!("m{i}")}))
        .collect();
    assert!(handle_op("rank", &json!({"models": models})).is_err());
}

#[test]
fn model_extra_fields_and_unknown_exact() {
    // Real catalog entries carry object/created/owned_by; they must not break rank.
    let out = handle_op(
        "rank",
        &json!({"models": [
            {"id": "zzz-unknown", "object": "model", "created": 1, "owned_by": "x"},
            {"id": "aaa-unknown", "object": "model"}
        ]}),
    )
    .unwrap();
    assert_eq!(
        out["unknown_pricing_models"],
        json!(["aaa-unknown", "zzz-unknown"])
    );
    assert_eq!(out["default_model"], json!(null));
    assert_eq!(out["ranked_known"], json!([]));
}
