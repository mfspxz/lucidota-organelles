use ref_rete_gate::{handle_op, organelle};
use serde_json::json;

#[test]
fn valid_absent_defaults_preserved() {
    let out = handle_op("prune", &json!({"packet": {"text_surface": "hello world"}})).unwrap();
    assert!(!out["pool"].as_array().unwrap().is_empty());
    let out = handle_op(
        "reward",
        &json!({"packet": {}, "result": {}, "runtime_ms": 0, "algorithm": "minhash"}),
    )
    .unwrap();
    assert_eq!(out["facts"], json!(0));
}

#[test]
fn defect_open_schemas_and_unbounded_echo() {
    let m = organelle().manifest();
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
    let e = handle_op("prune", &json!({"packet": {}, huge.clone(): 1})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    let e = handle_op(
        "reward",
        &json!({"packet": {}, "result": {}, "runtime_ms": 0, "algorithm": huge}),
    )
    .unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
}

#[test]
fn defect_packet_identity_and_text_budgets() {
    assert!(handle_op("prune", &json!({"packet": {"source_path": "a\u{1}b.pdf"}})).is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_ref": "r".repeat(100_000)}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"text_surface": "t".repeat(2_000_000)}})
    )
    .is_err());
    let terms: Vec<String> = (0..300)
        .map(|i| format!("T{i:04}{}", "k".repeat(4000)))
        .collect();
    assert!(handle_op("prune", &json!({"packet": {"ontology_terms": terms}})).is_err());
    assert!(handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": "c\u{1}",
        "selected_algorithm": "minhash", "reward": 1, "algorithm_pool": ["minhash"]}})
    )
    .is_err());
}

#[test]
fn defect_reward_nonfinite_as_null() {
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {}, "runtime_ms": 1e308, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op("reward", &json!({"packet": {}, "result": {"vram_penalty": 1e308}, "runtime_ms": 0, "algorithm": "minhash"})).is_err());
    // Exact-integer magnitude: 2^53+1 must not round through as_f64.
    assert!(handle_op("reward", &json!({"packet": {}, "result": {}, "runtime_ms": 9007199254740993u64, "algorithm": "minhash"})).is_err());
}

#[test]
fn defect_payload_and_hash_budgets_before_serialize() {
    let big = "p".repeat(2_000_000);
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "minhash",
        "packet": {"payload": {"x": big.clone()}}})
    )
    .is_err());
    assert!(handle_op("prune", &json!({"packet": {"payload": {"x": big}}})).is_err());
    // Deeply nested obj: recursion depth budget, not stack exhaustion.
    let mut v = json!(1);
    for _ in 0..500 {
        v = json!([v]);
    }
    assert!(handle_op("stable_hash", &json!({"obj": v})).is_err());
}

#[test]
fn guard_hash_canonical_and_minhash_deterministic() {
    let a = handle_op("stable_hash", &json!({"obj": {"b": 1, "a": 2}})).unwrap();
    let b = handle_op("stable_hash", &json!({"obj": {"a": 2, "b": 1}})).unwrap();
    assert_eq!(a["hash"], b["hash"]);
    let input =
        json!({"algorithm": "minhash", "packet": {"text_surface": "one two three four five six"}});
    assert_eq!(
        handle_op("execute", &input).unwrap(),
        handle_op("execute", &input).unwrap()
    );
}
