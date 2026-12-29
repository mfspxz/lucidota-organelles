use ref_mass_extraction::handle_op;
use serde_json::json;

#[test]
fn extract_json_exact() {
    let fenced = handle_op(
        "extract_json",
        &json!({"text": "```json\n{\"a\": 1, \"b\": [2, 3]}\n```"}),
    )
    .unwrap();
    assert_eq!(fenced["object"], json!({"a": 1, "b": [2, 3]}));
    let prose = handle_op("extract_json", &json!({"text": "noise {\"a\": 1} tail"})).unwrap();
    assert_eq!(prose["object"], json!({"a": 1}));
    let none = handle_op("extract_json", &json!({"text": "no object here"})).unwrap();
    assert_eq!(none["object"], json!(null));
}

#[test]
fn extract_jsonl_exact() {
    let lines = handle_op(
        "extract_jsonl",
        &json!({"text": "{\"id\": 1}\n{\"id\": 2}\nnot json"}),
    )
    .unwrap();
    assert_eq!(lines["records"], json!([{"id": 1}, {"id": 2}]));
    let wrapped = handle_op(
        "extract_jsonl",
        &json!({"text": "{\"records\": [{\"id\": 1}, {\"id\": 2}]}"}),
    )
    .unwrap();
    assert_eq!(wrapped["records"], json!([{"id": 1}, {"id": 2}]));
    let single = handle_op("extract_jsonl", &json!({"text": "{\"id\": 9}"})).unwrap();
    assert_eq!(single["records"], json!([{"id": 9}]));
    // A top-level array keeps every element, not just the first object.
    let array = handle_op(
        "extract_jsonl",
        &json!({"text": "[{\"id\": 1}, {\"id\": 2}]"}),
    )
    .unwrap();
    assert_eq!(array["records"], json!([{"id": 1}, {"id": 2}]));
}

#[test]
fn chunk_records_exact() {
    let out = handle_op(
        "chunk_records",
        &json!({"records": [1, 2, 3, 4, 5], "chunk_size": 2}),
    )
    .unwrap();
    assert_eq!(out["chunks"], json!([[1, 2], [3, 4], [5]]));
    let empty = handle_op("chunk_records", &json!({"records": [], "chunk_size": 3})).unwrap();
    assert_eq!(empty["chunks"], json!([]));
}

#[test]
fn merge_labels_exact() {
    let out = handle_op(
        "merge_labels",
        &json!({
            "records": [{"id": "r1", "full_text": "case text",
                         "sections": {"issues": "issue?", "conclusion": "held"}}],
            "labels": [{"id": "r1", "content_type": "case",
                        "reasoning_patterns": ["a"], "quality_score": 0.9,
                        "created_at": "t0"}],
            "source_file": "cases.jsonl", "source_sha": "abc", "now": "t1"}),
    )
    .unwrap();
    let pair = &out["pairs"][0];
    assert_eq!(pair["id"], json!("r1"));
    assert_eq!(pair["source"], json!("cases.jsonl"));
    assert_eq!(pair["content_type"], json!("case"));
    assert_eq!(pair["reasoning_patterns"], json!(["a"]));
    assert_eq!(pair["outcome"], json!("UNKNOWN"));
    assert_eq!(pair["quality_score"], json!(0.9));
    assert_eq!(
        pair["training_pair"]["messages"],
        json!([{"role": "user", "content": "issue?"},
               {"role": "assistant", "content": "held"}])
    );
    // sha256 of Python json.dumps(label, sort_keys=True) with its default
    // separators, computed independently.
    assert_eq!(
        pair["_hash_label"],
        json!("c3a7d7a96cd5ddf2e0709f165f15a59194c3b653ed4a4f0470331f374c39c088")
    );
    assert_eq!(pair["created_at"], json!("t0"));
    assert_eq!(pair["processed_at"], json!("t1"));
    // Unlabelled record: defaults, empty hash, now stamps.
    let bare = handle_op(
        "merge_labels",
        &json!({"records": [{"id": "r9", "messages": [{"role": "user", "content": "hi"}]}],
                "labels": [], "source_file": "s", "source_sha": "h", "now": "t1"}),
    )
    .unwrap();
    assert_eq!(bare["pairs"][0]["content_type"], json!("unknown"));
    assert_eq!(bare["pairs"][0]["quality_score"], json!(0.5));
    assert_eq!(bare["pairs"][0]["_hash_label"], json!(""));
    assert_eq!(bare["pairs"][0]["created_at"], json!("t1"));
}

#[test]
fn chunk_and_extract_malformed_rejected() {
    for bad in [
        json!({"records": {}, "chunk_size": 2}),
        json!({"chunk_size": 2}),
        json!({"records": [1]}),
        json!({"records": [1], "chunk_size": 0}),
        json!({"records": [1], "chunk_size": -1}),
        json!({"records": [1], "chunk_size": 1.5}),
        json!({"records": [1], "chunk_size": "2"}),
        json!({"records": [1], "chunk_size": true}),
    ] {
        assert!(handle_op("chunk_records", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("extract_json", &json!({"text": 7})).is_err());
    assert!(handle_op("extract_jsonl", &json!({})).is_err());
}

#[test]
fn merge_labels_malformed_rejected() {
    let base = |patch: serde_json::Value| {
        let mut v = json!({"records": [{"id": "r1", "messages": []}],
                           "labels": [{"id": "r1"}],
                           "source_file": "s", "source_sha": "h", "now": "t"});
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        v
    };
    for bad in [
        base(json!({"records": {}})),
        base(json!({"labels": {}})),
        base(json!({"labels": [7]})),
        base(json!({"labels": [{"content_type": "case"}]})),
        base(json!({"labels": [{"id": "  "}]})),
        base(json!({"labels": [{"id": "r1"}, {"id": " r1 "}]})),
        base(json!({"records": [7]})),
        base(json!({"records": [{"messages": []}]})),
        base(json!({"records": [{"id": "r1", "messages": "hi"}]})),
        base(json!({"records": [{"id": "r1", "messages": [7]}]})),
        base(json!({"records": [{"id": "r1", "full_text": 7}]})),
        base(json!({"labels": [{"id": "r1", "quality_score": "high"}]})),
        base(json!({"labels": [{"id": "r1", "quality_score": 1.5}]})),
        base(json!({"labels": [{"id": "r1", "reasoning_patterns": "a"}]})),
        base(json!({"labels": [{"id": "r1", "content_type": 7}]})),
        base(json!({"source_file": 7})),
        base(json!({"source_sha": null})),
        base(json!({"now": 7})),
        json!({"records": [], "labels": []}),
    ] {
        assert!(handle_op("merge_labels", &bad).is_err(), "{bad}");
    }
    // Multibyte full_text past 2000 bytes: char truncation, never a panic
    // on a non-char-boundary byte slice.
    let text = format!("a{}", "é".repeat(1500));
    let out = handle_op(
        "merge_labels",
        &json!({"records": [{"id": "r1", "full_text": text}], "labels": [],
                "source_file": "s", "source_sha": "h", "now": "t"}),
    )
    .unwrap();
    let content = out["pairs"][0]["training_pair"]["messages"][1]["content"]
        .as_str()
        .unwrap();
    assert_eq!(content.chars().count(), 1501);
    assert!(handle_op("nope", &json!({})).is_err());
}
