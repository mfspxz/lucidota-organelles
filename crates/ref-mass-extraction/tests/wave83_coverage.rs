use ref_mass_extraction::{handle_op, manifest};
use serde_json::json;
fn merge(patch: serde_json::Value) -> Result<serde_json::Value, impl std::fmt::Debug> {
    let mut v = json!({"records":[{"id":"r1"}],"labels":[{"id":"r1"}],
  "source_file":"s","source_sha":"h","now":"t"});
    v.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    handle_op("merge_labels", &v)
}
#[test]
fn valid_semantics_preserved83() {
    let v = merge(json!({})).unwrap();
    assert_eq!(v["pairs"][0]["id"], json!("r1"));
    let v = handle_op("extract_json", &json!({"text":"{\"a\":1}"})).unwrap();
    assert_eq!(v["object"], json!({"a":1}));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let get = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(get("merge_labels")["properties"].get("now").is_some());
    let mut i = json!({"text":"{}"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("extract_json", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let dup = merge(json!({"labels":[{"id":"a".repeat(5000)},{"id":"a".repeat(5000)}]}));
    assert!(format!("{:?}", dup.unwrap_err()).len() < 400);
}
#[test]
fn identity_bounds_and_total_budget83() {
    assert!(merge(json!({"source_file":"s".repeat(5000)})).is_err());
    assert!(merge(json!({"source_sha":"h\u{1}i"})).is_err());
    assert!(merge(json!({"now":"t".repeat(5000)})).is_err());
    assert!(merge(json!({"records":[{"id":"r".repeat(5000)}]})).is_err());
    assert!(merge(json!({"labels":[{"id":"r1","content_type":"c".repeat(5000)}]})).is_err());
    let codes: Vec<String> = (0..300)
        .map(|i| format!("c{i:03}{}", "x".repeat(3996)))
        .collect();
    assert!(merge(json!({"labels":[{"id":"r1","claim_codes":codes}]})).is_err());
}
#[test]
fn validation_order_before_clone83() {
    let recs: Vec<_> = (0..100_001).map(|_| json!(1)).collect();
    let e = handle_op("chunk_records", &json!({"records":recs,"chunk_size":"x"})).unwrap_err();
    assert!(e.message.contains("chunk_size"), "{}", e.message);
    let recs: Vec<_> = (0..100_001).map(|_| json!(1)).collect();
    let e = handle_op(
        "merge_labels",
        &json!({"records":recs,"labels":[],
  "source_file":"s","source_sha":"h","now":123}),
    )
    .unwrap_err();
    assert!(e.message.contains("now"), "{}", e.message);
    let e = merge(json!({"labels":[1],"source_file":123})).unwrap_err();
    assert!(format!("{e:?}").contains("source_file"));
}
#[test]
fn passthrough_and_output_budgets83() {
    // Extra-field passthrough total size unbudgeted (cloned + hashed).
    assert!(merge(json!({"labels":[{"id":"r1","blob":"x".repeat(1_100_000)}]})).is_err());
    assert!(merge(json!({"records":[{"id":"r1","blob":"x".repeat(1_100_000)}]})).is_err());
    // Message contents cloned in full, only then truncated to 4.
    let msgs: Vec<_> = (0..5)
        .map(|_| json!({"role":"user","content":"x".repeat(300_000)}))
        .collect();
    assert!(merge(json!({"records":[{"id":"r1","messages":msgs}]})).is_err());
    // extract_jsonl record count unbudgeted.
    let text = "{}\n".repeat(100_001);
    assert!(handle_op("extract_jsonl", &json!({"text":text})).is_err());
}
#[test]
fn pinned_semantics_guard83() {
    // Label id trim-normalization, numeric record id, absent now, small extras.
    let v = handle_op(
        "merge_labels",
        &json!({"records":[{"id":7,"extra":1}],
  "labels":[{"id":" 7 ","note":"x"}],"source_file":"s","source_sha":"h"}),
    )
    .unwrap();
    assert_eq!(v["pairs"][0]["id"], json!("7"));
    assert_eq!(v["pairs"][0]["created_at"], json!(""));
    let v = merge(json!({"labels":[{"id":"r1","quality_score":-0.0}]})).unwrap();
    assert_eq!(
        v["pairs"][0]["quality_score"].as_f64().unwrap().signum(),
        1.0
    );
}
