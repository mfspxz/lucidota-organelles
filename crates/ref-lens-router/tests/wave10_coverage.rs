use ref_lens_router::handle_op;
use serde_json::json;
fn inp() -> serde_json::Value {
    json!({"raw_command":"go","normalized_intent":"run","context":{"a":1}})
}
#[test]
fn payload_hash_exact() {
    // sha256 of {"context":{"a":1},"normalized_intent":"run","raw_command":"go"}
    let v = handle_op("payload_hash", &inp()).unwrap();
    assert_eq!(
        v["payload_sha256"],
        json!("aad63e99307fe1be42b441d74f159f35fc526ffb3f8c4a4f420ef25b282418f9")
    );
    let v = handle_op(
        "payload_hash",
        &json!({"raw_command":"","normalized_intent":"","context":{}}),
    )
    .unwrap();
    assert_eq!(
        v["payload_sha256"],
        json!("9b3b0beddf23ac5dc542053d49d486c8129f4ae1100b288750a7e22ed554c77a")
    );
}
#[test]
fn primitive_id_exact() {
    let v = handle_op("primitive_id", &inp()).unwrap();
    assert_eq!(v["primitive_id"], json!(24));
}
#[test]
fn ternary_vector_exact() {
    let v = handle_op("ternary_vector", &inp()).unwrap();
    assert_eq!(
        v["ternary_vector"],
        json!([0, 1, -1, -1, 1, 0, -1, 0, 0, 0, -1, 0])
    );
    let mut i = inp();
    i["dims"] = json!(4);
    let v = handle_op("ternary_vector", &i).unwrap();
    assert_eq!(v["ternary_vector"], json!([0, 1, -1, -1]));
    let mut i = inp();
    i["dims"] = json!(32);
    let v = handle_op("ternary_vector", &i).unwrap();
    assert_eq!(v["ternary_vector"].as_array().unwrap().len(), 32);
}
#[test]
fn confidence_exact() {
    let v = handle_op("confidence", &inp()).unwrap();
    assert_eq!(v["confidence_bps"], json!(8300));
    let v = handle_op(
        "confidence",
        &json!({"raw_command":"","normalized_intent":"","context":{}}),
    )
    .unwrap();
    assert_eq!(v["confidence_bps"], json!(4500));
    let v = handle_op(
        "confidence",
        &json!({"raw_command":" x ","normalized_intent":" ","context":{}}),
    )
    .unwrap();
    assert_eq!(v["confidence_bps"], json!(5700));
}
#[test]
fn route_stub_exact() {
    let mut i = inp();
    i["dry_run"] = json!(true);
    i["created_at"] = json!("t0");
    let v = handle_op("route_stub", &i).unwrap();
    assert_eq!(v["status"], json!("STUB_BACKEND_NOT_WIRED"));
    assert_eq!(v["dry_run"], json!(true));
    assert_eq!(v["primitive_id"], json!(24));
    assert_eq!(v["confidence_bps"], json!(8300));
    assert_eq!(v["backend"]["fast_path_claim"], json!(false));
    assert_eq!(v["db_check"]["checked"], json!(false));
    assert_eq!(v["created_at"], json!("t0"));
}
#[test]
fn defect_malformed_rejected_not_panic_or_default() {
    // dims>32 indexed past the 32-byte digest: panic. Negative dims wrapped.
    let mut i = inp();
    i["dims"] = json!(33);
    assert!(handle_op("ternary_vector", &i).is_err());
    let mut i = inp();
    i["dims"] = json!(-1);
    assert!(handle_op("ternary_vector", &i).is_err());
    let mut i = inp();
    i["dims"] = json!(0);
    assert!(handle_op("ternary_vector", &i).is_err());
    let mut i = inp();
    i["dims"] = json!("12");
    assert!(handle_op("ternary_vector", &i).is_err());
    // required fields missing/wrong type hashed as null/empty silently
    assert!(handle_op("payload_hash", &json!({})).is_err());
    assert!(handle_op(
        "confidence",
        &json!({"raw_command":42,"normalized_intent":"run","context":{}})
    )
    .is_err());
    assert!(handle_op(
        "confidence",
        &json!({"raw_command":"go","normalized_intent":"run","context":"x"})
    )
    .is_err());
    let mut i = inp();
    i["dry_run"] = json!("yes");
    assert!(handle_op("route_stub", &i).is_err());
    let mut i = inp();
    i["created_at"] = json!(42);
    assert!(handle_op("route_stub", &i).is_err());
}
