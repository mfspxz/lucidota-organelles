use ref_groq_chat::handle_op;
use serde_json::{json, Value};
#[test]
fn unknown_fields_rejected() {
    // Stray temperature/model must not be silently dropped.
    assert!(handle_op(
        "payload",
        &json!({"model":"m","messages":[{"role":"user","content":"hi"}],"temperature":0.5})
    )
    .is_err());
    assert!(handle_op(
        "build_messages",
        &json!({"system":"s","prompt":"hi","model":"m"})
    )
    .is_err());
    assert!(handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":"hi"}],"log_prompt":true})
    )
    .is_err());
    assert!(handle_op("payload", &json!([1])).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn inputs_capped() {
    let msgs: Vec<Value> = (0..100_001)
        .map(|_| json!({"role":"user","content":"hi"}))
        .collect();
    assert!(handle_op("payload", &json!({"model":"m","messages":msgs})).is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op("build_messages", &json!({"system":"s","prompt":big})).is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":big}]})
    )
    .is_err());
    let big_model = "m".repeat(1_001);
    assert!(handle_op(
        "payload",
        &json!({"model":big_model,"messages":[{"role":"user","content":"hi"}]})
    )
    .is_err());
}
#[test]
fn receipts_empty_content_exact() {
    let out = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":""}]}),
    )
    .unwrap();
    assert_eq!(out["receipts"][0]["content_chars"], json!(0));
    assert_eq!(
        out["receipts"][0]["content_sha256"],
        json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    );
    assert!(out["receipts"][0].get("content_text").is_none());
}
#[test]
fn payload_message_extra_fields_preserved() {
    // OpenAI-style message extras pass through untouched.
    let out = handle_op(
        "payload",
        &json!({"model":"m","messages":[
        {"role":"user","content":"hi","name":"zack"}]}),
    )
    .unwrap();
    assert_eq!(out["messages"][0]["name"], json!("zack"));
}
#[test]
fn build_messages_blank_system_preserved() {
    let out = handle_op("build_messages", &json!({"system":" \t","prompt":" hi "})).unwrap();
    assert_eq!(out, json!({"messages":[{"role":"user","content":" hi "}]}));
}
