use ref_batch_launcher::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH= /tmp/r.json \nREPORT_PATH=/other"}),
    )
    .unwrap();
    assert_eq!(o["report_path"], json!("/tmp/r.json")); // first wins, trimmed
    assert_eq!(o["returncode"], json!(124));
    assert_eq!(o["elapsed_ms"], json!(null));
    assert_eq!(o["batch_size"], json!(null));
    // batch / subreceipt passthrough keys preserved
    let o = handle_op("command", &json!({"batch":{"any":{"deep":[1,2]}}})).unwrap();
    assert!(o["cmd"][5].as_str().unwrap().contains("any"));
    let o = handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":["b","b"],"extra":1}}),
    )
    .unwrap();
    assert_eq!(o["blockers"], json!(["b", "b"]));
    assert_eq!(o["subreceipt"]["extra"], json!(1));
}
#[test]
fn unknown_fields_and_op_rejected() {
    assert!(handle_op("plan", &json!({"batches":[{}],"max_cloud_worker":1})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"max_token":10})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"execut":true})).is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","returncod":0})).is_err());
    assert!(handle_op("plan", &json!([])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn padded_identity_rejected() {
    assert!(handle_op("command", &json!({"batch":{},"python":" python3"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":" "})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":"llama "})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":[""]}})
    )
    .is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":[" b"]}})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let batches: Vec<_> = (0..100_001).map(|_| json!({})).collect();
    assert!(handle_op("plan", &json!({"batches":batches})).is_err());
    let stdout = "x".repeat(1_000_001);
    assert!(handle_op("parse_launch", &json!({"stdout":stdout})).is_err());
    let blockers: Vec<_> = (0..100_001).map(|i| format!("b{i}")).collect();
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":blockers}})
    )
    .is_err());
}
#[test]
fn batch_nesting_depth_capped() {
    // py_json_sorted_compact recursed unbounded on batch nesting
    let mut v = json!(1);
    for _ in 0..200 {
        v = json!([v]);
    }
    assert!(handle_op("command", &json!({"batch":{"x":v}})).is_err());
}
#[test]
fn mistyped_subreceipt_not_ignored() {
    // without REPORT_PATH these were silently dropped instead of rejected
    assert!(handle_op("parse_launch", &json!({"stdout":"x","subreceipt":"nope"})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"x","subreceipt":{"blockers":[7]}})
    )
    .is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"x","subreceipt":{"blockers":"b"}})
    )
    .is_err());
}
