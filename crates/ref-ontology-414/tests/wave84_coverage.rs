use ref_ontology_414::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_preserved() {
    let r = handle_op("lookup", &json!({"symbol":"FACT_OBSERVED"})).unwrap();
    assert_eq!(r["index"], json!(1));
    let r = handle_op("symbols", &json!({"offset":413,"limit":1})).unwrap();
    assert_eq!(r["symbols"], json!(["THE_SPIRAL_IS_COMPLETE"]));
}
#[test]
fn guard_count_and_unknown_symbol() {
    let r = handle_op("count", &json!({})).unwrap();
    assert_eq!(r["symbols"], json!(414));
    assert!(handle_op("lookup", &json!({"symbol":"NOPE"})).unwrap()["index"].is_null());
}
#[test]
fn defect_schema_closed() {
    for c in manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}
#[test]
fn defect_unknown_field_echo_bounded() {
    let k = "x".repeat(5000);
    let e = handle_op("count", &json!({k:1})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn defect_unknown_op_block_echo_bounded() {
    let big = "y".repeat(5000);
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(e.message.len() < 200);
    let e = handle_op("block", &json!({"name":"z".repeat(4000)})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn defect_control_identity_rejected() {
    assert!(handle_op("lookup", &json!({"symbol":"FACT\u{1}_OBSERVED"})).is_err());
    assert!(handle_op("block", &json!({"name":"Logic &\u{7} Code"})).is_err());
}
