use ref_temporal_motifs::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"events": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd optionals must not silently fall back to defaults.
    assert!(handle_op(
        "sessionize",
        &json!({"events": [{"t":0},{"t":10}], "gap_second": 5})
    )
    .is_err());
    assert!(handle_op("bursts", &json!({"events": [{"kind":"a"}], "keys": "kind"})).is_err());
    assert!(handle_op(
        "motifs",
        &json!({"sessions": [[{"type":"a"}]], "min_suppor": 1})
    )
    .is_err());
    assert!(handle_op("sessionize", &json!([1, 2])).is_err());
    assert!(handle_op("bursts", &json!("x")).is_err());
    assert!(handle_op("motifs", &json!(null)).is_err());
}

#[test]
fn caps_enforced() {
    let ev: Vec<_> = (0..100_001).map(|i| json!({"t": i, "type": "a"})).collect();
    assert!(handle_op("sessionize", &json!({"events": ev})).is_err());
    let ev: Vec<_> = (0..100_001).map(|_| json!({"type": "a"})).collect();
    assert!(handle_op("bursts", &json!({"events": ev})).is_err());
    let sess: Vec<_> = (0..100_001).map(|_| json!([{"type": "a"}])).collect();
    assert!(handle_op("motifs", &json!({"sessions": sess})).is_err());
    // One huge session is also unbounded pattern work.
    let big: Vec<_> = (0..100_001).map(|_| json!({"type": "a"})).collect();
    assert!(handle_op("motifs", &json!({"sessions": [big]})).is_err());
}

#[test]
fn whitespace_key_and_values_rejected() {
    assert!(handle_op("bursts", &json!({"key": " ", "events": [{" ": "a"}]})).is_err());
    assert!(handle_op("bursts", &json!({"events": [{"type": " "}]})).is_err());
    assert!(handle_op("bursts", &json!({"events": [{"type": ""}]})).is_err());
    assert!(handle_op("motifs", &json!({"sessions": [[{"type": "  "}]]})).is_err());
}

#[test]
fn exact_values() {
    // Equal timestamps keep input order (stable sort); gap 0 splits any increase.
    let out = handle_op(
        "sessionize",
        &json!({"gap_seconds": 0, "events": [
        {"t": 5, "type": "b"}, {"t": 5, "type": "a"}, {"t": 6, "type": "c"}]}),
    )
    .unwrap();
    assert_eq!(out["sizes"], json!([2, 1]));
    assert_eq!(out["sessions"][0][0]["type"], json!("b"));
    assert_eq!(out["sessions"][0][1]["type"], json!("a"));
    // counts a=2,b=2: mean 2, sd fallback 1, z=0 for both, insertion order.
    let out = handle_op(
        "bursts",
        &json!({"events": [
        {"type":"b"},{"type":"a"},{"type":"b"},{"type":"a"}]}),
    )
    .unwrap();
    assert_eq!(out["bursts"][0]["key"], json!("b"));
    assert_eq!(out["bursts"][0]["z_score"].as_f64().unwrap(), 0.0);
    assert_eq!(out["bursts"][1]["key"], json!("a"));
    // min_support 1 keeps singletons in first-seen order.
    let out = handle_op(
        "motifs",
        &json!({"min_support": 1, "sessions": [
        [{"type":"x"}], [{"type":"y"}], [{"type":"x"}]]}),
    )
    .unwrap();
    assert_eq!(
        out["motifs"],
        json!([{"pattern":["x"],"support":2},{"pattern":["y"],"support":1}])
    );
}

#[test]
fn defaults_and_event_passthrough_preserved() {
    // Absent gap_seconds=1800, key="type", min_support=2.
    let out = handle_op("sessionize", &json!({"events": [
        {"t": 0, "type": "a", "payload": {"deep": [1, 2]}}, {"t": 1800, "type": "b", "extra": true}]})).unwrap();
    assert_eq!(out["sizes"], json!([2]));
    assert_eq!(out["sessions"][0][0]["payload"], json!({"deep": [1, 2]}));
    assert_eq!(out["sessions"][0][1]["extra"], json!(true));
    let out = handle_op(
        "motifs",
        &json!({"sessions": [[{"type":"a","t":1}],[{"type":"a","t":9}]]}),
    )
    .unwrap();
    assert_eq!(out["motifs"], json!([{"pattern":["a"],"support":2}]));
}
