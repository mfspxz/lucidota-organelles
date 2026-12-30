use ref_domain_pack::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("workorders", &json!({"name":"x"})).is_err());
    assert!(handle_op("workorders", &json!("x")).is_err());
    // Typo'd max_tokens must not silently default to 2500; stray model ignored no more.
    assert!(handle_op("payload", &json!({"prompt":"hi","max_token":10})).is_err());
    assert!(handle_op("payload", &json!({"prompt":"hi","model":"other"})).is_err());
    assert!(handle_op("strip_fences", &json!({"content":"x","lang":"yaml"})).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn payload_defaults_preserved() {
    let out = handle_op("payload", &json!({"prompt":"héllo"})).unwrap();
    assert_eq!(out["max_tokens"], json!(2500));
    assert_eq!(out["messages"][0]["content"], json!("héllo"));
}
#[test]
fn strip_fences_crlf_and_unicode_bytes() {
    let out = handle_op(
        "strip_fences",
        &json!({"content":"```yaml\r\nhéllo\r\n```"}),
    )
    .unwrap();
    assert_eq!(out["code"], json!("héllo"));
    assert_eq!(out["bytes"], json!(6));
}
#[test]
fn workorders_table_exact() {
    let out = handle_op("workorders", &json!({})).unwrap();
    let wo = out["workorders"].as_array().unwrap();
    assert_eq!(wo.len(), 9);
    assert_eq!(wo[6]["name"], json!("lever_ledger"));
    assert_eq!(wo[6]["out_file"], json!("scripts/lever_ledger.py"));
}
#[test]
fn strip_fences_inner_fence_preserved_quirk() {
    // Upstream extraction: first fence opens, last fence closes.
    let out = handle_op("strip_fences", &json!({"content":"```py\na```b\n```"})).unwrap();
    assert_eq!(out["code"], json!("a```b"));
}
