use ref_runtime_caps::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved74() {
    assert_eq!(
        handle_op("constants", &json!({})).unwrap()["MAX_TEXT_CHARS"],
        json!(20000)
    );
    let o = handle_op("cap_text", &json!({"s":"hello","limit":2})).unwrap();
    assert_eq!(o["text"], json!("he"));
    assert_eq!(o["truncated"], json!(true));
    let o = handle_op("bounded_payload", &json!({"payload":{"b":1,"a":2}})).unwrap();
    assert_eq!(o["text"], json!("{\"a\": 2, \"b\": 1}"));
    assert_eq!(
        handle_op("array_budget", &json!({"sizes":[3,4]})).unwrap()["total"],
        json!(7)
    );
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let by = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(by("cap_text")["properties"].get("limit").is_some());
    assert!(by("bounded_payload")["properties"]
        .get("max_chars")
        .is_some());
    assert!(by("array_budget")["properties"].get("max_elems").is_some());
    assert!(by("clamp_int")["properties"].get("name").is_some());
}
#[test]
fn identity_and_echo_bounds74() {
    let long = "x".repeat(4097);
    assert!(handle_op("clamp_int", &json!({"name":long,"x":1,"lo":0,"hi":2})).is_err());
    assert!(handle_op("clamp_int", &json!({"name":"a\nb","x":1,"lo":0,"hi":2})).is_err());
    let mut inp = json!({});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("constants", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn optional_first_masking74() {
    let e = handle_op("cap_text", &json!({"limit":"x"})).unwrap_err();
    assert!(e.message.contains("limit"), "{}", e.message);
    let e = handle_op("bounded_payload", &json!({"max_chars":"x"})).unwrap_err();
    assert!(e.message.contains("max_chars"), "{}", e.message);
    let e = handle_op("cap_text", &json!({"s":"a".repeat(1000001),"limit":"x"})).unwrap_err();
    assert!(e.message.contains("limit"), "{}", e.message);
}
#[test]
fn payload_total_budget74() {
    // each string under the 1M cap, total unbounded: full render allocated before truncation
    let p = json!({"a":"x".repeat(600000),"b":"y".repeat(600000)});
    assert!(handle_op("bounded_payload", &json!({"payload":p,"max_chars":5})).is_err());
    let p = json!({"a":"x".repeat(999999)});
    let o = handle_op("bounded_payload", &json!({"payload":p,"max_chars":5})).unwrap();
    assert_eq!(o["text"].as_str().unwrap().chars().count(), 5);
    assert_eq!(o["truncated"], json!(true));
}
#[test]
fn guard_property74() {
    for falsy in [json!(null), json!({}), json!([]), json!(false), json!("")] {
        assert_eq!(
            handle_op("bounded_payload", &json!({"payload":falsy})).unwrap()["text"],
            json!("{}")
        );
    }
    let o = handle_op("bounded_payload", &json!({"payload":{"z":-0.0}})).unwrap();
    assert_eq!(o["text"], json!("{\"z\": -0.0}"));
    let o = handle_op("cap_text", &json!({"s":"ab","limit":2})).unwrap();
    assert_eq!(o["truncated"], json!(false));
    assert_eq!(
        handle_op("cap_text", &json!({"s":null})).unwrap()["text"],
        json!("")
    );
}
