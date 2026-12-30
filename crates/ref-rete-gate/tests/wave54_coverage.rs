use ref_rete_gate::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    // Unknown packet fields are passthrough data, not rejected.
    let r = handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "text_surface": "ordinary",
                           "custom_field": {"nested": [1, 2]}}}),
    )
    .unwrap();
    assert_eq!(r["file_type"], "TEXT");
    let r = handle_op(
        "plan",
        &json!({"pool": ["minhash", "lora_preemption"],
                "selected_algorithm": "lora_preemption",
                "packet": {"text_surface": "x"}}),
    )
    .unwrap();
    assert_eq!(r["selected_engine"], "gpu_q4_deepseek");
    let r = handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": 2},
                "runtime_ms": 250.0, "algorithm": "minhash"}),
    )
    .unwrap();
    assert_eq!(r["facts"], 2);
    // Canonical key order depends on serde_json preserve_order feature
    // unification across the workspace; assert only order-free facts.
    let r = handle_op("stable_hash", &json!({"obj": {"a": 2}})).unwrap();
    assert_eq!(r["canonical"], "{\"a\":2}");
    assert_eq!(r["hash"].as_str().unwrap().len(), 64);
    let r = handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": "c1", "selected_algorithm": "minhash",
                              "reward": 0.5, "algorithm_pool": ["minhash", "ternary_router"]}}),
    )
    .unwrap();
    assert_eq!(r["propensity"], 0.5);
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("prune", &json!({"packet": {}, "verbose": true})).is_err());
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "minhash",
                "packet": {}, "seed": 1})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {}, "runtime_ms": 1.0,
                "algorithm": "minhash", "bonus": 5})
    )
    .is_err());
    assert!(handle_op("stable_hash", &json!({"obj": {}, "algo": "md5"})).is_err());
    assert!(handle_op(
        "execute",
        &json!({"algorithm": "minhash", "packet": {"text_surface": "a b c"}, "timeout": 5})
    )
    .is_err());
    assert!(handle_op("bandit_update", &json!({"decision": {}, "lr": 0.1})).is_err());
    for bad in [json!("x"), json!([1]), json!(null)] {
        assert!(handle_op("prune", &bad).is_err(), "{bad}");
    }
}

#[test]
fn prune_fail_open_defaults_rejected() {
    // Missing/non-object packet silently produced a default pool.
    assert!(handle_op("prune", &json!({})).is_err());
    assert!(handle_op("prune", &json!({"packet": "x"})).is_err());
    assert!(handle_op("prune", &json!({"packet": null})).is_err());
    // Mistyped existing_paths silently meant "all paths exist".
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt"}, "existing_paths": "x"})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt"}, "existing_paths": [7]})
    )
    .is_err());
    // Mistyped read fields silently defaulted.
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "injection_flag": "true"}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "ontology_terms": "TIME"}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "ontology_terms": ["TIME", 7]}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "ontology_terms": [" TIME"]}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "text_surface": 42}})
    )
    .is_err());
    assert!(handle_op("prune", &json!({"packet": {"source_path": 42}})).is_err());
}

#[test]
fn friction_payload_defects_rejected() {
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.pdf", "payload": "HIGH"}})
    )
    .is_err());
    // Padded / unknown explicit friction silently fell through to scoring.
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.pdf", "payload": {"friction": " HIGH "}}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.pdf", "payload": {"friction": "SEVERE"}}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "payload": {"friction": 9}}})
    )
    .is_err());
    // Negative/mistyped activity counts silently lowered the score.
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt",
                           "compressed_activity": {"error_count": -100}}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt",
                           "compressed_activity": {"error_count": "many"}}})
    )
    .is_err());
    assert!(handle_op(
        "prune",
        &json!({"packet": {"source_path": "a.txt", "compressed_activity": "x"}})
    )
    .is_err());
}

#[test]
fn plan_and_reward_identity_and_range_defects() {
    // Unknown/duplicate/padded algorithms silently mapped to cpu engine.
    for pool in [
        json!(["minhash", "nope_algo"]),
        json!(["minhash", "minhash"]),
        json!([" minhash"]),
        json!([]),
    ] {
        assert!(
            handle_op(
                "plan",
                &json!({"pool": pool, "selected_algorithm": "minhash", "packet": {}})
            )
            .is_err(),
            "{pool}"
        );
    }
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "nope_algo", "packet": {}})
    )
    .is_err());
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "minhash", "packet": "x"})
    )
    .is_err());
    // Mistyped velocity shadowed by fallback chain; negative velocity.
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "minhash",
                "packet": {"payload": {"mamba_read_velocity": "fast"}}})
    )
    .is_err());
    assert!(handle_op(
        "plan",
        &json!({"pool": ["minhash"], "selected_algorithm": "minhash",
                "packet": {"payload": {"mamba_read_velocity": -1.0}}})
    )
    .is_err());
    // Reward: unknown algorithm, negative runtime (bonus), mistyped facts.
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {}, "runtime_ms": 1.0, "algorithm": "nope_algo"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": 1},
                "runtime_ms": -250.0, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": "3"},
                "runtime_ms": 1.0, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": -2},
                "runtime_ms": 1.0, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": 1, "vram_penalty": -5.0},
                "runtime_ms": 1.0, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": "x", "result": {}, "runtime_ms": 1.0, "algorithm": "minhash"})
    )
    .is_err());
    assert!(handle_op(
        "reward",
        &json!({"packet": {}, "result": "x", "runtime_ms": 1.0, "algorithm": "minhash"})
    )
    .is_err());
}

#[test]
fn execute_bandit_hash_vacuous_and_mistyped_rejected() {
    // Missing obj hashed "null" silently.
    assert!(handle_op("stable_hash", &json!({})).is_err());
    let big = "x".repeat(100_001);
    assert!(handle_op("stable_hash", &json!({"obj": big})).is_err());
    // Missing/non-object decision produced empty ids + propensity 1.
    assert!(handle_op("bandit_update", &json!({})).is_err());
    assert!(handle_op("bandit_update", &json!({"decision": "x"})).is_err());
    assert!(handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": 7, "selected_algorithm": "minhash",
                              "reward": 0.5, "algorithm_pool": ["minhash"]}})
    )
    .is_err());
    assert!(handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": "c", "selected_algorithm": "minhash",
                              "reward": "high", "algorithm_pool": ["minhash"]}})
    )
    .is_err());
    assert!(handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": "c", "selected_algorithm": "minhash",
                              "reward": 0.5, "algorithm_pool": "minhash"}})
    )
    .is_err());
    assert!(handle_op(
        "bandit_update",
        &json!({"decision": {"context_id": "c", "selected_algorithm": "minhash",
                              "reward": 0.5, "algorithm_pool": []}})
    )
    .is_err());
    // Mistyped artifact_exists silently false; empty-text minhash vacuous.
    assert!(handle_op(
        "execute",
        &json!({"algorithm": "treelite_date_router",
                "packet": {"text_surface": "2026-01-01"}, "artifact_exists": "yes"})
    )
    .is_err());
    assert!(handle_op(
        "execute",
        &json!({"algorithm": "minhash", "packet": {"text_surface": ""}})
    )
    .is_err());
    assert!(handle_op("execute", &json!({"algorithm": "minhash", "packet": "x"})).is_err());
}
