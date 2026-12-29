use ref_p6_dedup::handle_op;
use serde_json::json;

#[test]
fn canonical_key_exact() {
    let out = handle_op(
        "canonical_key",
        &json!({"model": " GPT-X ", "config": " {\"b\":2,\"a\":1} "}),
    )
    .unwrap();
    assert_eq!(out["model"], json!("gpt-x"));
    assert_eq!(out["config"], json!("{\"a\":1,\"b\":2}"));
    let plain = handle_op("canonical_key", &json!({"model": "M", "config": " plain "})).unwrap();
    assert_eq!(plain["config"], json!("plain"));
    let nested = handle_op(
        "canonical_key",
        &json!({"model": "m", "config": "{\"a\":[1,2]}"}),
    )
    .unwrap();
    assert_eq!(nested["config"], json!("{\"a\":[1,2]}"));
    // Nested object keys sort too, regardless of serde_json preserve_order
    // feature unification from elsewhere in the workspace.
    let deep = handle_op(
        "canonical_key",
        &json!({"model": "m", "config": "{\"b\":{\"d\":4,\"c\":3},\"a\":1}"}),
    )
    .unwrap();
    assert_eq!(deep["config"], json!("{\"a\":1,\"b\":{\"c\":3,\"d\":4}}"));
}

#[test]
fn group_by_hash_exact() {
    let out = handle_op(
        "group_by_hash",
        &json!({"refs": [
            {"content_sha256": "h2", "chunk_id": "c2"},
            {"content_sha256": "h1", "chunk_id": "c3"},
            {"content_sha256": "h2", "chunk_id": "c1"}
        ]}),
    )
    .unwrap();
    assert_eq!(
        out["tasks"],
        json!([
            {"content_sha256": "h1", "rep_chunk_id": "c3", "members": ["c3"]},
            {"content_sha256": "h2", "rep_chunk_id": "c1", "members": ["c1", "c2"]}
        ])
    );
    let empty = handle_op("group_by_hash", &json!({"refs": []})).unwrap();
    assert_eq!(empty["tasks"], json!([]));
}

#[test]
fn fan_out_filter_constants_exact() {
    let out = handle_op(
        "fan_out",
        &json!({"members": ["c1", "c2"], "rep_chunk_id": "c1",
                "content_sha256": "h", "model": "m", "config": "cfg"}),
    )
    .unwrap();
    assert_eq!(out["count"], json!(2));
    assert_eq!(
        out["rows"][1],
        json!({"chunk_id": "c2", "content_sha256": "h", "model": "m",
               "config": "cfg", "rep_chunk_id": "c1",
               "state": "embedded", "queue_from": "blocked"})
    );
    for (text, scope, filtered) in [
        (" \n\t", "whitespace", true),
        (" x ", "whitespace", false),
        ("---", "whitespace", false),
        ("---###>>>", "separators", true),
        ("---x", "separators", false),
        ("", "separators", true),
    ] {
        let out = handle_op("is_filtered", &json!({"text": text, "scope": scope})).unwrap();
        assert_eq!(out["filtered"], json!(filtered), "{text:?} {scope}");
        assert_eq!(out["scope"], json!(scope));
    }
    let constants = handle_op("constants", &json!({})).unwrap();
    assert_eq!(
        constants,
        json!({"lease_secs": 600, "heartbeat_secs": 60,
               "max_registry_attempts": 3, "max_error_chars": 500,
               "drain_batch_size": 8, "busy_timeout_ms": 30000,
               "max_sweep_passes": 10})
    );
}

#[test]
fn canonical_malformed_rejected() {
    assert!(handle_op("canonical_key", &json!({"model": "  ", "config": "x"})).is_err());
    assert!(handle_op("canonical_key", &json!({"config": "x"})).is_err());
    assert!(handle_op("canonical_key", &json!({"model": "m", "config": " "})).is_err());
    assert!(handle_op("canonical_key", &json!({"model": "m"})).is_err());
}

#[test]
fn group_malformed_rejected() {
    // Malformed refs used to group together under the empty hash / empty chunk.
    assert!(handle_op("group_by_hash", &json!({"refs": [{}]})).is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [{"content_sha256": "", "chunk_id": "c1"}]})
    )
    .is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [{"content_sha256": "h", "chunk_id": 1}]})
    )
    .is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [
            {"content_sha256": "h", "chunk_id": "c1"},
            {"content_sha256": "h", "chunk_id": "c1"}
        ]})
    )
    .is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [
            {"content_sha256": "h1", "chunk_id": "c1"},
            {"content_sha256": "h2", "chunk_id": "c1"}
        ]})
    )
    .is_err());
    assert!(handle_op("group_by_hash", &json!({})).is_err());
}

#[test]
fn fan_out_filter_malformed_rejected() {
    let base = json!({"members": ["c1", "c2"], "rep_chunk_id": "c1",
                      "content_sha256": "h", "model": "m", "config": "cfg"});
    let patched = |patch: serde_json::Value| {
        let mut v = base.clone();
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        v
    };
    assert!(handle_op("fan_out", &patched(json!({"members": ["c1", "c1"]}))).is_err());
    assert!(handle_op("fan_out", &patched(json!({"members": ["c1", " "]}))).is_err());
    assert!(handle_op("fan_out", &patched(json!({"rep_chunk_id": "c9"}))).is_err());
    assert!(handle_op("fan_out", &patched(json!({"content_sha256": ""}))).is_err());
    assert!(handle_op("fan_out", &patched(json!({"model": 1}))).is_err());
    let mut no_config = base.clone();
    no_config.as_object_mut().unwrap().remove("config");
    assert!(handle_op("fan_out", &no_config).is_err());
    // Unknown/missing scope used to silently fall back to whitespace semantics.
    assert!(handle_op("is_filtered", &json!({"text": "---"})).is_err());
    assert!(handle_op("is_filtered", &json!({"text": "---", "scope": "separator"})).is_err());
    assert!(handle_op("is_filtered", &json!({"text": "---", "scope": 1})).is_err());
}
