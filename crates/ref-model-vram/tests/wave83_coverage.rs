use ref_model_vram::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved83() {
    let v = handle_op("plan", &json!({"payload":{}})).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    let v = handle_op(
        "token_ceiling",
        &json!({"payload":{"tags":["mtime_snapshot"]}}),
    )
    .unwrap();
    assert_eq!(v["ceiling"], json!(256));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
        assert!(s["properties"].get("payload").is_some(), "{}", c["op"]);
    }
    let mut i = json!({"payload":{}});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("plan", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let dup = json!({"payload":{},"manifests":[{"adapter_id":"a".repeat(5000)},{"adapter_id":"a".repeat(5000)}]});
    assert!(handle_op("plan", &dup).unwrap_err().message.len() < 200);
}
#[test]
fn identity_bounds_and_total_budgets83() {
    assert!(handle_op("plan", &json!({"payload":{"model_id":"m".repeat(5000)}})).is_err());
    assert!(handle_op("plan", &json!({"payload":{"model_id":"m\u{1}n"}})).is_err());
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":["a".repeat(5000)]},"manifests":[]})
    )
    .is_err());
    assert!(handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":"a\u{1}b"},"manifests":[]})
    )
    .is_err());
    assert!(handle_op(
        "token_ceiling",
        &json!({"payload":{"tags":["t".repeat(5000)]}})
    )
    .is_err());
    // Total manifest identity chars unbudgeted.
    let mans: Vec<_> = (0..300)
        .map(|i| json!({"adapter_id":format!("a{i:03}{}","x".repeat(3996))}))
        .collect();
    assert!(handle_op("plan", &json!({"payload":{},"manifests":mans})).is_err());
    // Total gguf path entries across manifests unbudgeted.
    let paths = |p: &str| {
        (0..60_000)
            .map(|i| format!("{p}{i}.gguf"))
            .collect::<Vec<_>>()
    };
    let mans = json!([{"adapter_id":"a","adapter_gguf_paths":paths("a")},
                 {"adapter_id":"b","adapter_gguf_paths":paths("b")}]);
    assert!(handle_op("plan", &json!({"payload":{},"manifests":mans})).is_err());
}
#[test]
fn validation_order_and_shadowed_fields83() {
    // Malformed manifests masked mistyped payload scalars.
    let e = handle_op(
        "plan",
        &json!({"payload":{"budget_vram_mb":"x"},
  "manifests":[{"adapter_id":"a"},{"adapter_id":"a"}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("integer MB"), "{}", e.message);
    // Short-circuit || masked mistyped shadowed embedding booleans.
    let e = handle_op(
        "plan",
        &json!({"payload":{"embedding_requested":true,"dynamic_embedding":"x"}}),
    )
    .unwrap_err();
    assert!(e.message.contains("dynamic_embedding"), "{}", e.message);
    let e = handle_op(
        "plan",
        &json!({"payload":{"embedding_requested":true,"embedding_flash":"x"}}),
    )
    .unwrap_err();
    assert!(e.message.contains("embedding_flash"), "{}", e.message);
    // Padded / signed integer strings accepted unlike every other identity.
    assert!(handle_op("plan", &json!({"payload":{"budget_vram_mb":" 4096 "}})).is_err());
    assert!(handle_op("plan", &json!({"payload":{"budget_vram_mb":"+4096"}})).is_err());
}
#[test]
fn clone_before_cap_borrowed_shape83() {
    // Requested list cloned/validated entry-by-entry before the count cap.
    let ids: Vec<_> = (0..100_001).map(|_| json!(1)).collect();
    let e = handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":ids},"manifests":[]}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
    // Tag array scanned with no total entry budget.
    let tags: Vec<_> = (0..100_001).map(|_| json!("t")).collect();
    assert!(handle_op("token_ceiling", &json!({"payload":{"tags":tags}})).is_err());
    // Manifests cloned in full before validation caps.
    let mans: Vec<_> = (0..100_001).map(|_| json!(1)).collect();
    let e = handle_op("plan", &json!({"payload":{},"manifests":mans})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
#[test]
fn pinned_semantics_guard83() {
    // Integer-string MB, comma list spaces, substring tag, duplicate request dedup.
    let v = handle_op(
        "plan",
        &json!({"payload":{"budget_vram_mb":"4096","adapter_ids":"a, b, a",
  "tags":["x mtime_snapshot y"]},
  "manifests":[{"adapter_id":"a","hot_swap_ready":true},{"adapter_id":"b"}]}),
    )
    .unwrap();
    assert_eq!(v["budget_vram_mb"], json!(4096));
    assert_eq!(v["lora_context_token_ceiling"], json!(256));
    let v = handle_op(
        "select_adapters",
        &json!({"payload":{"adapter_ids":["missing"]},"manifests":[]}),
    )
    .unwrap();
    assert_eq!(
        v["adapters"][0]["status"],
        json!("requested_missing_manifest")
    );
}
