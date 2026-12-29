use ref_model_vram::handle_op;
use serde_json::json;
#[test]
fn token_ceiling_exact() {
    assert_eq!(
        handle_op("token_ceiling", &json!({"payload": {}})).unwrap(),
        json!({"ceiling": 512})
    );
    assert_eq!(
        handle_op(
            "token_ceiling",
            &json!({"payload": {"tags": ["mtime_snapshot"]}})
        )
        .unwrap(),
        json!({"ceiling": 256})
    );
    assert_eq!(
        handle_op(
            "token_ceiling",
            &json!({"payload": {}, "state": {"labels": "x mtime_snapshot y"}})
        )
        .unwrap(),
        json!({"ceiling": 256})
    );
    assert_eq!(
        handle_op("token_ceiling", &json!({"payload": {"tag": "other"}})).unwrap(),
        json!({"ceiling": 512})
    );
}
#[test]
fn select_adapters_exact() {
    let out = handle_op(
        "select_adapters",
        &json!({
        "payload": {"adapter_ids": "a,missing,a"},
        "state": {"digest": "sha-b"},
        "manifests": [
            {"adapter_id": "a", "source_sha256": "sha-a"},
            {"adapter_id": "b", "source_sha256": "sha-b"}]}),
    )
    .unwrap();
    let ids: Vec<&str> = out["adapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["adapter_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a", "missing", "b"]);
    assert_eq!(
        out["adapters"][1]["status"],
        json!("requested_missing_manifest")
    );
    let by_id = handle_op(
        "select_adapters",
        &json!({
        "payload": {"adapter_id": "b", "lora_adapter_ids": ["a", "b"]},
        "manifests": [{"adapter_id": "a"}, {"adapter_id": "b"}]}),
    )
    .unwrap();
    let ids: Vec<&str> = by_id["adapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["adapter_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["b", "a"]);
}
#[test]
fn dual_engine_exact() {
    let out = handle_op(
        "dual_engine",
        &json!({"payload":
        {"budget_vram_mb": 4096, "gpu_total_mb": 8192}}),
    )
    .unwrap();
    assert_eq!(out["decision"], json!("allow"));
    assert_eq!(out["budget_mb"], json!(4096));
    assert_eq!(out["estimated_resident_mb"], json!(2450));
    assert_eq!(out["adapter_headroom_mb"], json!(1134));
    assert_eq!(out["can_hot_swap_q4_lora"], json!(true));
    assert_eq!(out["lora_context_token_ceiling"], json!(512));
    let defer = handle_op("dual_engine", &json!({"payload": {"budget_vram_mb": 2000}})).unwrap();
    assert_eq!(defer["decision"], json!("defer"));
    assert_eq!(defer["adapter_headroom_mb"], json!(0));
    assert_eq!(defer["can_hot_swap_q4_lora"], json!(false));
    // GPU total caps the budget.
    let capped = handle_op(
        "dual_engine",
        &json!({"payload":
        {"budget_vram_mb": 8192, "gpu_total_mb": 4096}}),
    )
    .unwrap();
    assert_eq!(capped["budget_mb"], json!(4096));
}
#[test]
fn plan_exact() {
    let out = handle_op(
        "plan",
        &json!({
        "payload": {"budget_vram_mb": 4096, "vram_reserve_mb": 768,
                    "adapter_ids": ["a"], "embedding_requested": true},
        "manifests": [{"adapter_id": "a", "expected_vram_mb": 128,
                       "hot_swap_ready": true}]}),
    )
    .unwrap();
    assert_eq!(out["decision"], json!("allow"));
    assert_eq!(out["effective_budget_mb"], json!(4096));
    assert_eq!(out["allocatable_now_mb"], json!(3328));
    assert_eq!(out["estimated_resident_mb"], json!(1928));
    assert_eq!(out["headroom_after_attached_mb"], json!(1400));
    let actions: Vec<&str> = out["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        actions,
        ["load_model", "attach_adapter", "flash_embedding_then_evict"]
    );
    let reject = handle_op("plan", &json!({"payload": {"budget_vram_mb": 1000}})).unwrap();
    assert_eq!(reject["decision"], json!("reject"));
    assert_eq!(reject["slots"][0]["action"], json!("reject_slot"));
    let defer = handle_op(
        "plan",
        &json!({
        "payload": {"adapter_ids": ["a"]},
        "manifests": [{"adapter_id": "a", "expected_vram_mb": 128}]}),
    )
    .unwrap();
    assert_eq!(defer["decision"], json!("defer"));
    assert_eq!(defer["slots"][1]["action"], json!("defer_adapter"));
}
#[test]
fn malformed_payload_state_manifests_rejected() {
    for bad in [
        json!({}),
        json!({"payload": null}),
        json!({"payload": "x"}),
        json!({"payload": {}, "state": 7}),
        json!({"payload": {}, "manifests": "x"}),
        json!({"payload": {}, "manifests": [7]}),
        json!({"payload": {}, "manifests": [{"expected_vram_mb": 1}]}),
        json!({"payload": {}, "manifests": [{"adapter_id": ""}]}),
        json!({"payload": {}, "manifests": [
                    {"adapter_id": "a"}, {"adapter_id": "a"}]}),
    ] {
        assert!(handle_op("plan", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("select_adapters", &json!({"payload": {}})).is_err());
    assert!(handle_op("token_ceiling", &json!({"payload": {"tags": 7}})).is_err());
    assert!(handle_op("token_ceiling", &json!({"payload": {"tags": ["ok", 7]}})).is_err());
    assert!(handle_op("nope", &json!({"payload": {}})).is_err());
}
#[test]
fn malformed_fields_rejected_not_defaulted() {
    for payload in [
        json!({"budget_vram_mb": -1}),
        json!({"budget_vram_mb": 1.5}),
        json!({"budget_vram_mb": true}),
        json!({"budget_vram_mb": null}),
        json!({"budget_vram_mb": "lots"}),
        json!({"vram_reserve_mb": -1}),
        json!({"base_model_vram_mb": -5}),
        json!({"gpu_total_mb": -1}),
        json!({"gpu_total_mb": 1.5}),
        json!({"gpu_free_mb": "x"}),
        json!({"embedding_requested": "yes"}),
        json!({"model_id": 7}),
        json!({"model_id": ""}),
        json!({"adapter_id": 7}),
        json!({"adapter_ids": ["a", 7]}),
        json!({"adapter_ids": [""]}),
        json!({"adapter_ids": 7}),
        json!({"source_sha256": 7}),
        json!({"budget_vram_mb": 9999999999999999i64}),
    ] {
        assert!(
            handle_op("plan", &json!({"payload": payload})).is_err(),
            "{payload}"
        );
    }
    // Adapter manifest fields are validated too (negative MB used to
    // inflate remaining headroom when attached).
    for manifest in [
        json!({"adapter_id": "a", "expected_vram_mb": -128, "hot_swap_ready": true}),
        json!({"adapter_id": "a", "expected_vram_mb": 1.5, "hot_swap_ready": true}),
        json!({"adapter_id": "a", "hot_swap_ready": "yes"}),
        json!({"adapter_id": "a", "adapter_gguf_paths": "x.gguf"}),
        json!({"adapter_id": "a", "adapter_gguf_paths": [""]}),
        json!({"adapter_id": "a", "source_sha256": 7}),
    ] {
        assert!(
            handle_op(
                "plan",
                &json!({"payload": {"adapter_ids": ["a"]},
            "manifests": [manifest]})
            )
            .is_err(),
            "{manifest}"
        );
    }
    assert!(handle_op(
        "dual_engine",
        &json!({"payload": {"gpu_total_mb": "4096x"}})
    )
    .is_err());
}
