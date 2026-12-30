use ref_hammer_audit::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_prompt_parse_receipt_filter() {
    let o = handle_op("prompt", &json!({"path":"scripts/a.py","content":"x=1"})).unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("scripts/a.py"));
    let o = handle_op(
        "parse_response",
        &json!({"text":"{\"violations\":[],\"verdict\":\"CLEAN\"}"}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("CLEAN"));
    let o = handle_op(
        "receipt",
        &json!({"findings":[{"violations":[],"verdict":"CLEAN"}],"ts":"2026-12-29"}),
    )
    .unwrap();
    assert_eq!(o["status"], json!("PASS"));
    let o = handle_op(
        "recent_filter",
        &json!({"changed":["scripts/a.py","x.py"],"existing":["scripts/a.py"]}),
    )
    .unwrap();
    assert_eq!(o["targets"], json!(["scripts/a.py"]));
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
    assert!(m["contracts"][0]["input_schema"]["properties"]
        .get("max_chars")
        .is_some());
    assert!(m["contracts"][2]["input_schema"]["properties"]
        .get("model")
        .is_some());
    assert!(m["contracts"][3]["input_schema"]["properties"]
        .get("max_files")
        .is_some());
}
#[test]
fn defect_identity_bounds_and_control() {
    assert!(handle_op("prompt", &json!({"path":"p".repeat(4097),"content":"x"})).is_err());
    assert!(handle_op("prompt", &json!({"path":"a\nb.py","content":"x"})).is_err());
    assert!(handle_op("receipt", &json!({"findings":[],"ts":"t".repeat(4097)})).is_err());
    assert!(handle_op("receipt", &json!({"findings":[],"ts":"t","model":"m\nn"})).is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed":["scripts/a\nb.py"],"existing":[]})
    )
    .is_err());
}
#[test]
fn defect_mistyped_optionals_not_masked() {
    let e = handle_op("receipt", &json!({"model":7})).unwrap_err();
    assert!(e.message.contains("model"), "{}", e.message);
    let e = handle_op("recent_filter", &json!({"max_files":"x"})).unwrap_err();
    assert!(e.message.contains("max_files"), "{}", e.message);
    let e = handle_op("prompt", &json!({"max_chars":"x"})).unwrap_err();
    assert!(e.message.contains("max_chars"), "{}", e.message);
}
#[test]
fn defect_total_violations_budget_and_bounded_echo() {
    let v: Vec<_> = (0..60_000)
        .map(|_| json!({"law":"SLOP","line":1,"detail":"d"}))
        .collect();
    let f = json!({"violations":v,"verdict":"VIOLATIONS_FOUND"});
    assert!(handle_op("receipt", &json!({"findings":[f.clone(),f],"ts":"t"})).is_err());
    let text = format!(
        "{{\"violations\":[],\"verdict\":\"{}\"}}",
        "v".repeat(100_000)
    );
    let o = handle_op("parse_response", &json!({"text":text})).unwrap();
    assert_eq!(o["verdict"], json!("PARSE_ERROR"));
    assert!(o["error"].as_str().unwrap().len() < 200, "{}", o["error"]);
}
#[test]
fn guard_parse_error_and_absent_model() {
    let o = handle_op("parse_response", &json!({"text":"not json"})).unwrap();
    assert_eq!(o["verdict"], json!("PARSE_ERROR"));
    let o = handle_op("receipt", &json!({"findings":[],"ts":"t"})).unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(o["status"], json!("PASS"));
}
