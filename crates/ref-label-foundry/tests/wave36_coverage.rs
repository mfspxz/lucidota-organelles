use ref_label_foundry::handle_op;
use serde_json::{json, Value};
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("aggregate", &json!({"batches":[],"batch":[]})).is_err());
    // Typo'd threshold must not silently default to 0.65.
    assert!(handle_op(
        "errors",
        &json!({"docs":[],"given":[],"probs":[],"thresholdd":0.5})
    )
    .is_err());
    assert!(handle_op("aggregate", &json!([1])).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn records_and_docs_capped() {
    let recs: Vec<Value> = (0..100_001)
        .map(|_| json!({"doc_id":"d","label":1}))
        .collect();
    assert!(handle_op("aggregate", &json!({"batches":[recs]})).is_err());
    let docs: Vec<Value> = (0..100_001).map(|_| json!({})).collect();
    let given: Vec<Value> = (0..100_001).map(|_| json!(0)).collect();
    let probs: Vec<Value> = (0..100_001).map(|_| json!(0.0)).collect();
    assert!(handle_op("errors", &json!({"docs":docs,"given":given,"probs":probs})).is_err());
}
#[test]
fn aggregate_order_and_confidence_exact() {
    let out = handle_op(
        "aggregate",
        &json!({"batches":[[
        {"doc_id":"b","label":0},{"doc_id":"a","label":1},
        {"doc_id":"b","label":0},{"doc_id":"b","label":1},
        {"doc_id":"a","label":-1}]]}),
    )
    .unwrap();
    let l = out["labels"].as_array().unwrap();
    assert_eq!(l[0]["doc_id"], json!("b"));
    assert_eq!(l[0]["label"], json!(0));
    assert!((l[0]["confidence"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-12);
    assert_eq!(l[1]["doc_id"], json!("a"));
    assert_eq!(l[1]["confidence"], json!(1.0));
}
#[test]
fn errors_tie_order_stable() {
    let out = handle_op(
        "errors",
        &json!({
        "docs":[{"id":"a"},{"id":"b"},{"id":"c"}],
        "given":[0,0,0],"probs":[0.9,0.9,0.9]}),
    )
    .unwrap();
    let ids: Vec<&str> = out["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["doc_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["a", "b", "c"]);
}
#[test]
fn errors_default_threshold_boundary() {
    let out = handle_op(
        "errors",
        &json!({
        "docs":[{"id":"a"},{"id":"b"}],"given":[0,0],"probs":[0.65,0.64]}),
    )
    .unwrap();
    assert_eq!(out["errors"].as_array().unwrap().len(), 1);
    assert_eq!(out["errors"][0]["doc_id"], json!("a"));
}
