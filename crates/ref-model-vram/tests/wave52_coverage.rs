use ref_model_vram::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // Integer-string MB (upstream int() coercion), comma adapter list with
    // spaces, substring mtime tag, absent fields default.
    let out = handle_op(
        "plan",
        &json!({"payload":{"budget_vram_mb":"4096",
        "adapter_ids":"a, b","tags":["x mtime_snapshot y"]},
        "manifests":[{"adapter_id":"a","hot_swap_ready":true},{"adapter_id":"b"}]}),
    )
    .unwrap();
    assert_eq!(out["budget_vram_mb"], json!(4096));
    assert_eq!(out["lora_context_token_ceiling"], json!(256));
    assert_eq!(
        handle_op("token_ceiling", &json!({"payload":{}})).unwrap()["ceiling"],
        json!(512)
    );
}
#[test]
fn unknown_fields_and_op_status() {
    // Typo'd budget silently defaulted to 4096.
    assert!(handle_op("plan", &json!({"payload":{"budget_vram_mbb":1000}})).is_err());
    assert!(handle_op("plan", &json!({"payload":{},"manifestz":[]})).is_err());
    assert!(handle_op("plan", &json!({"payload":{},"state":{"digestt":"x"}})).is_err());
    assert!(handle_op(
        "plan",
        &json!({"payload":{"adapter_ids":["a"]},
        "manifests":[{"adapter_id":"a","expected_vram_mbb":1}]})
    )
    .is_err());
    // Field irrelevant to op must not be silently ignored either.
    assert!(handle_op("token_ceiling", &json!({"payload":{"budget_vram_mb":1}})).is_err());
    assert!(handle_op("plan", &json!("x")).is_err());
    assert_eq!(
        handle_op("nope", &json!({"payload":{}})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn padded_and_duplicate_identities() {
    for p in [
        json!({"payload":{"adapter_id":" a "},"manifests":[{"adapter_id":"a"}]}),
        json!({"payload":{"adapter_ids":[" a"]},"manifests":[{"adapter_id":"a"}]}),
        json!({"payload":{"model_id":" m "}}),
        json!({"payload":{"source_sha256":" sha "},"manifests":[]}),
        json!({"payload":{"adapter_ids":["a"]},"manifests":[{"adapter_id":" a"}]}),
        json!({"payload":{"adapter_ids":["a"]},"manifests":[{"adapter_id":"a","adapter_gguf_paths":[" x.gguf"]}]}),
        json!({"payload":{"adapter_ids":["a"]},"manifests":[{"adapter_id":"a","adapter_gguf_paths":["x.gguf","x.gguf"]}]}),
        json!({"payload":{"adapter_ids":["a"]},"manifests":[{"adapter_id":"a","source_sha256":" sha"}]}),
        // duplicate source_sha makes sha selection ambiguous
        json!({"payload":{},"state":{"digest":"sha"},"manifests":[
            {"adapter_id":"a","source_sha256":"sha"},{"adapter_id":"b","source_sha256":"sha"}]}),
    ] {
        assert!(
            handle_op("select_adapters", &p).is_err() || handle_op("plan", &p).is_err(),
            "{p}"
        );
    }
    // The plan-only cases above must fail on plan specifically:
    assert!(handle_op("plan", &json!({"payload":{"model_id":" m "}})).is_err());
}
#[test]
fn present_fields_validated_even_when_shadowed() {
    // base_model_id mistyped ignored when model_id present; embedding_model
    // mistyped ignored when embedding not requested; sha256 mistyped ignored
    // when digest present.
    assert!(handle_op(
        "plan",
        &json!({"payload":{"model_id":"m","base_model_id":7}})
    )
    .is_err());
    assert!(handle_op("plan", &json!({"payload":{"embedding_model":7}})).is_err());
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"sha256":7},
        "state":{"digest":"x"},"manifests":[]})
    )
    .is_err());
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"source_sha256":7,"sha256":"x"},
        "manifests":[]})
    )
    .is_err());
}
#[test]
fn caps() {
    let mans: Vec<_> = (0..100_001)
        .map(|i| json!({"adapter_id":format!("a{i}")}))
        .collect();
    assert!(handle_op("select_adapters", &json!({"payload":{},"manifests":mans})).is_err());
    let ids: Vec<_> = (0..100_001).map(|i| json!(format!("a{i}"))).collect();
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":ids},"manifests":[]})
    )
    .is_err());
    let paths: Vec<_> = (0..100_001).map(|i| json!(format!("p{i}.gguf"))).collect();
    assert!(handle_op(
        "plan",
        &json!({"payload":{"adapter_ids":["a"]},
        "manifests":[{"adapter_id":"a","adapter_gguf_paths":paths}]})
    )
    .is_err());
}
#[test]
fn select_empty_request_is_empty_not_invented() {
    // Vacuous select stays valid+empty; missing-manifest marker preserved.
    let out = handle_op("select_adapters", &json!({"payload":{},"manifests":[]})).unwrap();
    assert_eq!(out["adapters"], json!([]));
    let out = handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_id":"zzz"},
        "manifests":[]}),
    )
    .unwrap();
    assert_eq!(
        out["adapters"][0]["status"],
        json!("requested_missing_manifest")
    );
    // ...but a blank comma-only request is malformed, not empty.
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":" , ,"},
        "manifests":[]})
    )
    .is_err());
}
