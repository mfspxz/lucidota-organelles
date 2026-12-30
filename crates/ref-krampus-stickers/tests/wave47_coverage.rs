use ref_krampus_stickers::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_feature_typos_rejected() {
    assert!(handle_op("normalize", &json!({"text": "a b", "bogus": 1})).is_err());
    assert!(
        handle_op("river_label", &json!({"features": {"goal_signall": 5}})).is_err(),
        "typo feature silently ignored"
    );
    assert!(handle_op("entropy", &json!("abc")).is_err(), "non-object");
    // component_kind is not a normalize field.
    assert!(handle_op("normalize", &json!({"text": "a", "component_kind": "x"})).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("normalizee", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn padded_component_kind_rejected() {
    for kind in [" python_function", "python_function ", " markdown"] {
        assert!(
            handle_op(
                "river_label",
                &json!({"features": {}, "component_kind": kind})
            )
            .is_err(),
            "padded kind {kind:?} silently mislabelled"
        );
    }
    // Unpadded semantics preserved.
    let out = handle_op(
        "river_label",
        &json!({"features": {}, "component_kind": "python_function"}),
    )
    .unwrap();
    assert_eq!(out["label"], "algorithm_or_tool");
}
#[test]
fn unbounded_text_capped_and_links_linear() {
    let big = "a ".repeat(600_000); // 1.2M chars
    assert!(handle_op("normalize", &json!({"text": big})).is_err());
    assert!(handle_op("links", &json!({"text": big})).is_err());
    // Quadratic markdown scan: 200k '[' with no ']' must finish fast
    // (run is timeout-bounded by the lane; a hang counts as failure).
    let brackets = "[".repeat(200_000);
    let out = handle_op("links", &json!({"text": brackets})).unwrap();
    assert_eq!(out["links"], json!([]));
    // Many bare URLs: dedup must not be O(tokens*links).
    let urls: String = (0..20_000)
        .map(|i| format!("https://example.com/{i} "))
        .collect();
    let out = handle_op("links", &json!({"text": urls})).unwrap();
    assert_eq!(out["links"].as_array().unwrap().len(), 10_000);
}
#[test]
fn neg_zero_entropy_and_score_edges() {
    // Single distinct char: -1*log2(1) = -0.0 serialized as -0.0.
    let out = handle_op("entropy", &json!({"text": "aaaa"})).unwrap();
    assert_eq!(out["entropy"].to_string(), "0.0");
    let out = handle_op("entropy", &json!({"text": ""})).unwrap();
    assert_eq!(out["entropy"].to_string(), "0.0");
    // Score overflow ratio clamps, negative clamps (preserved).
    let out = handle_op(
        "sticker_score",
        &json!({"value": 1e308, "full_scale": 1e-308}),
    )
    .unwrap();
    assert_eq!(out["score"], 10000);
    let out = handle_op("sticker_score", &json!({"value": -5, "full_scale": 10})).unwrap();
    assert_eq!(out["score"], 0);
}
#[test]
fn valid_semantics_preserved() {
    // Entropy first-10000-chars contract preserved.
    let text = format!("{}{}", "a".repeat(10_000), "b".repeat(10_000));
    let out = handle_op("entropy", &json!({"text": text})).unwrap();
    assert_eq!(out["entropy"].to_string(), "0.0");
    // Absent component_kind defaults to archive label.
    let out = handle_op("river_label", &json!({"features": {}})).unwrap();
    assert_eq!(out["label"], "archive_component");
    // Known feature still fires.
    let out = handle_op("river_label", &json!({"features": {"goal_signal": 1}})).unwrap();
    assert_eq!(out["label"], "goal_or_todo");
    // Markdown + wikilink + bare URL extraction unchanged.
    let out = handle_op(
        "links",
        &json!({"text": "[a](https://x.com) [[Page|p]] https://y.com/z."}),
    )
    .unwrap();
    assert_eq!(out["links"].as_array().unwrap().len(), 3);
}
