use ref_layer_view::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_canonical_month_derive() {
    let o = handle_op("canonical_id", &json!({"pairs":[["b","2"],["a","1"]]})).unwrap();
    assert_eq!(o["canonical"], json!("{\"a\":\"1\",\"b\":\"2\"}"));
    assert_eq!(
        handle_op("month_to_quarter", &json!({"month":"2026-11"})).unwrap()["quarter"],
        json!("2026-Q4")
    );
    let d = handle_op(
        "derive_stats",
        &json!({"nodes":[{"id":"a","type":"document"}],
        "edges":[{"subject":"a","object":"ghost","predicate":"knows","timestamp":"2026"}]}),
    )
    .unwrap();
    assert_eq!(d["entity_nodes"], json!(1));
    assert_eq!(d["dangling_objects"], json!(1));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
}
#[test]
fn defect_identity_length_and_control_bounded() {
    let long = "a".repeat(4097);
    assert!(handle_op("canonical_id", &json!({"pairs":[[long,"1"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs":[["a\nb","1"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs":[["a","v".repeat(4097)]]})).is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes":[{"id":"a".repeat(4097)}],"edges":[]})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes":[],"edges":[{"subject":"a","object":"b","predicate":"p".repeat(4097)}]})
    )
    .is_err());
}
#[test]
fn defect_canonical_total_payload_budget() {
    let pairs: Vec<_> = (0..300)
        .map(|i| json!([format!("k{i}"), "v".repeat(4096)]))
        .collect();
    let e = handle_op("canonical_id", &json!({"pairs":pairs})).unwrap_err();
    assert!(
        e.message.contains("cap") || e.message.contains("budget"),
        "{}",
        e.message
    );
}
#[test]
fn defect_error_messages_bounded() {
    let long = "x".repeat(5000);
    let mut inp = serde_json::Map::new();
    inp.insert(long.clone(), json!(1));
    let e = handle_op("month_to_quarter", &serde_json::Value::Object(inp)).unwrap_err();
    assert!(e.message.len() < 128, "{}", e.message.len());
    let e = handle_op(&long, &json!({})).unwrap_err();
    assert!(e.message.len() < 128, "{}", e.message.len());
}
#[test]
fn guard_empty_and_null_semantics() {
    let o = handle_op("canonical_id", &json!({"pairs":[]})).unwrap();
    assert_eq!(o["canonical"], json!("{}"));
    let d = handle_op(
        "derive_stats",
        &json!({"nodes":[{"id":"a","type":null,"extra":1}],
        "edges":[{"subject":"a","object":"a","predicate":"p","timestamp":null,"extra":2}]}),
    )
    .unwrap();
    assert_eq!(d["edges_with_timestamps"], json!(0));
    let r = handle_op("month_range", &json!({"min":"2026-12","max":"2027-02"})).unwrap();
    assert_eq!(r["months"], json!(["2026-12", "2027-01", "2027-02"]));
}
