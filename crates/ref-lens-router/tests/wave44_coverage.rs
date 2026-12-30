use ref_lens_router::handle_op;
use serde_json::json;
fn inp() -> serde_json::Value {
    json!({"raw_command":"go","normalized_intent":"run","context":{"a":1}})
}
#[test]
fn valid_semantics_preserved() {
    // blank commands and padded text keep established confidence semantics
    let v = handle_op(
        "confidence",
        &json!({"raw_command":" x ","normalized_intent":" ","context":{}}),
    )
    .unwrap();
    assert_eq!(v["confidence_bps"], json!(5700));
    // db_check passthrough and null default preserved in route_stub
    let mut i = inp();
    i["db_check"] = json!({"checked":true,"rows":3});
    let v = handle_op("route_stub", &i).unwrap();
    assert_eq!(v["db_check"], json!({"checked":true,"rows":3}));
    let mut i = inp();
    i["db_check"] = json!(null);
    let v = handle_op("route_stub", &i).unwrap();
    assert_eq!(v["db_check"]["checked"], json!(false));
    // dims default 12
    let v = handle_op("ternary_vector", &inp()).unwrap();
    assert_eq!(v["ternary_vector"].as_array().unwrap().len(), 12);
}
#[test]
fn unknown_fields_rejected() {
    // typo'd dims silently defaulted to 12
    let mut i = inp();
    i["dimss"] = json!(4);
    assert!(handle_op("ternary_vector", &i).is_err());
    // cross-op fields silently dropped
    let mut i = inp();
    i["dry_run"] = json!(true);
    assert!(handle_op("payload_hash", &i).is_err());
    let mut i = inp();
    i["created_at"] = json!("t0");
    assert!(handle_op("confidence", &i).is_err());
    let mut i = inp();
    i["db_check"] = json!({"checked":true});
    assert!(handle_op("primitive_id", &i).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &inp()).unwrap_err();
    assert_eq!(e.code, "not_found");
    // unknown op was masked by input validation (rejected, not not_found)
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("confidence", &json!([1])).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    // context nesting depth: py_json recursion was unbounded
    let mut ctx = json!(1);
    for _ in 0..101 {
        ctx = json!({"a": ctx});
    }
    let mut i = inp();
    i["context"] = ctx;
    assert!(handle_op("payload_hash", &i).is_err());
    // context node count unbounded
    let mut i = inp();
    i["context"] = json!({"a": vec![0; 100_001]});
    assert!(handle_op("payload_hash", &i).is_err());
    // command strings unbounded
    let mut i = inp();
    i["raw_command"] = json!("x".repeat(1_000_001));
    assert!(handle_op("confidence", &i).is_err());
    // db_check passthrough nesting unbounded
    let mut deep = json!(1);
    for _ in 0..101 {
        deep = json!([deep]);
    }
    let mut i = inp();
    i["db_check"] = deep;
    assert!(handle_op("route_stub", &i).is_err());
}
#[test]
fn mistyped_optionals_rejected() {
    let mut i = inp();
    i["dims"] = json!(null);
    assert!(handle_op("ternary_vector", &i).is_err());
    let mut i = inp();
    i["dry_run"] = json!(null);
    assert!(handle_op("route_stub", &i).is_err());
    let mut i = inp();
    i["created_at"] = json!(null);
    assert!(handle_op("route_stub", &i).is_err());
}
#[test]
fn context_string_length_capped() {
    let mut i = inp();
    i["context"] = json!({"a": "x".repeat(1_000_001)});
    assert!(handle_op("payload_hash", &i).is_err());
    let mut i = inp();
    i["normalized_intent"] = json!("x".repeat(1_000_001));
    assert!(handle_op("confidence", &i).is_err());
}
