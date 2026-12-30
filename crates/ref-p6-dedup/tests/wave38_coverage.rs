use ref_p6_dedup::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"refs": "junk"})).is_err();
    assert!(e);
    assert_eq!(
        handle_op("nope", &json!({"refs": "junk"}))
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "canonical_key",
        &json!({"model": "m", "config": "{}", "extra": 1})
    )
    .is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [{"content_sha256": "h", "chunk_id": "a", "size": 3}]})
    )
    .is_err());
    assert!(handle_op("group_by_hash", &json!({"refs": [], "extra": 1})).is_err());
    assert!(handle_op(
        "fan_out",
        &json!({"members": ["a"], "rep_chunk_id": "a",
        "content_sha256": "h", "model": "m", "config": "c", "extra": 1})
    )
    .is_err());
    assert!(handle_op(
        "is_filtered",
        &json!({"text": "x", "scope": "whitespace", "extra": 1})
    )
    .is_err());
    assert!(handle_op("constants", &json!({"extra": 1})).is_err());
    assert!(handle_op("canonical_key", &json!([1])).is_err());
    assert!(handle_op("constants", &json!("x")).is_err());
}

#[test]
fn caps_enforced() {
    let refs: Vec<_> = (0..100_001)
        .map(|i| json!({"content_sha256": "h", "chunk_id": format!("c{i}")}))
        .collect();
    assert!(handle_op("group_by_hash", &json!({"refs": refs})).is_err());
    let members: Vec<_> = (0..100_001).map(|i| format!("c{i}")).collect();
    assert!(handle_op(
        "fan_out",
        &json!({"members": members, "rep_chunk_id": "c0",
        "content_sha256": "h", "model": "m", "config": "c"})
    )
    .is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op("canonical_key", &json!({"model": "m", "config": big})).is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op("is_filtered", &json!({"text": big, "scope": "whitespace"})).is_err());
}

#[test]
fn padded_ids_normalized() {
    // " h" and "h" are the same hash; padded chunk ids trim like model does.
    let out = handle_op(
        "group_by_hash",
        &json!({"refs": [
        {"content_sha256": " h ", "chunk_id": " b "},
        {"content_sha256": "h", "chunk_id": "a"}]}),
    )
    .unwrap();
    assert_eq!(out["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(out["tasks"][0]["content_sha256"], json!("h"));
    assert_eq!(out["tasks"][0]["members"], json!(["a", "b"]));
    assert_eq!(out["tasks"][0]["rep_chunk_id"], json!("a"));
    // Duplicate after trimming is a duplicate.
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs": [
        {"content_sha256": "h", "chunk_id": " a"},
        {"content_sha256": "h", "chunk_id": "a "}]})
    )
    .is_err());
    let out = handle_op(
        "fan_out",
        &json!({"members": [" a ", "b"], "rep_chunk_id": " a",
        "content_sha256": " h ", "model": " m ", "config": " c "}),
    )
    .unwrap();
    assert_eq!(out["rows"][0]["chunk_id"], json!("a"));
    assert_eq!(out["rows"][0]["content_sha256"], json!("h"));
    assert_eq!(out["rows"][0]["rep_chunk_id"], json!("a"));
}

#[test]
fn exact_values() {
    // Canonical config sorts keys recursively; non-JSON config passes trimmed.
    let out = handle_op(
        "canonical_key",
        &json!({"model": "  GPT-X ", "config": "{\"b\":1,\"a\":{\"d\":2,\"c\":3}}"}),
    )
    .unwrap();
    assert_eq!(out["model"], json!("gpt-x"));
    assert_eq!(out["config"], json!("{\"a\":{\"c\":3,\"d\":2},\"b\":1}"));
    let out = handle_op("canonical_key", &json!({"model": "m", "config": " plain "})).unwrap();
    assert_eq!(out["config"], json!("plain"));
    assert_eq!(
        handle_op(
            "is_filtered",
            &json!({"text": "---", "scope": "separators"})
        )
        .unwrap()["filtered"],
        json!(true)
    );
    assert_eq!(
        handle_op(
            "is_filtered",
            &json!({"text": "---", "scope": "whitespace"})
        )
        .unwrap()["filtered"],
        json!(false)
    );
    assert_eq!(
        handle_op(
            "is_filtered",
            &json!({"text": " -x- ", "scope": "separators"})
        )
        .unwrap()["filtered"],
        json!(false)
    );
    let out = handle_op("constants", &json!({})).unwrap();
    assert_eq!(out["lease_secs"], json!(600));
    assert_eq!(out["drain_batch_size"], json!(8));
}

#[test]
fn defaults_and_empty_preserved() {
    let out = handle_op("group_by_hash", &json!({"refs": []})).unwrap();
    assert_eq!(out["tasks"], json!([]));
    let out = handle_op(
        "fan_out",
        &json!({"members": ["a"], "rep_chunk_id": "a",
        "content_sha256": "h", "model": "m", "config": "c"}),
    )
    .unwrap();
    assert_eq!(out["count"], json!(1));
    assert_eq!(out["rows"][0]["state"], json!("embedded"));
    assert_eq!(out["rows"][0]["queue_from"], json!("blocked"));
}
