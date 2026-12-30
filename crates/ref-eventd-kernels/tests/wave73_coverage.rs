use ref_eventd_kernels::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_all_ops() {
    let o = handle_op("debounce_sim", &json!({"events_ms":[0],"debounce_secs":10})).unwrap();
    assert_eq!(o["fires_ms"], json!([11000]));
    let o = handle_op("ledger_chunk", &json!({"data":"a\nb\n","path":"p"})).unwrap();
    assert_eq!(o["fired"].as_array().unwrap().len(), 2);
    let o = handle_op("interval_decision", &json!({"output":"hi"})).unwrap();
    assert_eq!(o["fire"], json!(true));
    let o = handle_op(
        "ignore_filter",
        &json!({"paths":["a/target/x.rs"],"ignore_dirs":["target"]}),
    )
    .unwrap();
    assert_eq!(o["skip"], json!(true));
    let o = handle_op("effective", &json!({})).unwrap();
    assert_eq!(o["debounce_secs"], json!(10));
}
#[test]
fn defect_manifest_schemas_closed_optionals_declared() {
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
    // runtime optionals must not be schema-required
    assert_eq!(
        m["contracts"][0]["input_schema"]["required"],
        json!(["events_ms"])
    );
    assert_eq!(
        m["contracts"][1]["input_schema"]["required"],
        json!(["data"])
    );
    let iv = &m["contracts"][2]["input_schema"]["properties"];
    assert!(iv.get("emit_kind").is_some() && iv.get("prev_hash").is_some());
}
#[test]
fn defect_identity_bounds_and_control() {
    assert!(handle_op(
        "ledger_chunk",
        &json!({"data":"x\n","path":"p".repeat(4097)})
    )
    .is_err());
    assert!(handle_op("ledger_chunk", &json!({"data":"x\n","pattern":"a\nb"})).is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output":"hi","emit_kind":"a\nb"})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":["a/b"],"ignore_dirs":["d".repeat(4097)]})
    )
    .is_err());
    assert!(handle_op("ignore_filter", &json!({"paths":["a\nb"],"ignore_dirs":[]})).is_err());
}
#[test]
fn defect_mistyped_optionals_not_masked() {
    let e = handle_op("ledger_chunk", &json!({"offset":"x"})).unwrap_err();
    assert!(e.message.contains("offset"), "{}", e.message);
    let e = handle_op("interval_decision", &json!({"emit_kind":7})).unwrap_err();
    assert!(e.message.contains("emit_kind"), "{}", e.message);
    let e = handle_op("ledger_chunk", &json!({"pattern":7})).unwrap_err();
    assert!(e.message.contains("pattern"), "{}", e.message);
}
#[test]
fn defect_caps_from_shape_before_clone() {
    let mut paths: Vec<_> = (0..100_000).map(|i| json!(format!("p{i}"))).collect();
    paths.push(json!(7));
    let e = handle_op("ignore_filter", &json!({"paths":paths,"ignore_dirs":[]})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    let mut dirs: Vec<_> = (0..100_000).map(|i| json!(format!("d{i}"))).collect();
    dirs.push(json!(7));
    let e = handle_op("ignore_filter", &json!({"paths":["a"],"ignore_dirs":dirs})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_floors_and_partial_line() {
    let o = handle_op("effective", &json!({"debounce_secs":0,"every_secs":1})).unwrap();
    assert_eq!(o["debounce_secs"], json!(2));
    assert_eq!(o["every_secs"], json!(30));
    let o = handle_op("ledger_chunk", &json!({"data":"a\npartial"})).unwrap();
    assert_eq!(o["fired"].as_array().unwrap().len(), 1);
    assert_eq!(o["new_offset"], json!(2));
}
