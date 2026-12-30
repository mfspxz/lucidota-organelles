use ref_groq_delegate::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","filez":[]})
    )
    .is_err());
    assert!(handle_op("sha", &json!({"text":"abc","texxt":"x"})).is_err());
    assert!(handle_op("parse_result", &json!({"stdout":"hi","subreciept":{}})).is_err());
    for inp in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("sha", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn caps_enforced() {
    let files: Vec<_> = (0..100_001).map(|i| json!(format!("f{i}.rs"))).collect();
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","files":files})
    )
    .is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op("sha", &json!({"text":big.clone()})).is_err());
    assert!(handle_op("parse_result", &json!({"stdout":big})).is_err());
    assert!(handle_op("prompt", &json!({"kind":"k","ontology":{},"task":big})).is_err());
}
#[test]
fn blank_kind_task_files_rejected() {
    assert!(handle_op("prompt", &json!({"kind":" ","ontology":{},"task":"t"})).is_err());
    assert!(handle_op("prompt", &json!({"kind":"k","ontology":{},"task":"  "})).is_err());
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","files":["a.rs",""]})
    )
    .is_err());
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","files":[" "]})
    )
    .is_err());
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","files":[" a.rs"]})
    )
    .is_err());
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"t","files":["a.rs","a.rs"]})
    )
    .is_err());
}
#[test]
fn subreceipt_without_path_not_dropped() {
    // caller-supplied subreceipt content was silently dropped when stdout
    // carried no receipt path
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"hello","subreceipt":{"summary":"done","extra":1}}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!(null));
    assert_eq!(o["data"]["summary"], json!("done"));
    assert_eq!(o["data"]["extra"], json!(1));
}
#[test]
fn defaults_and_passthrough_preserved() {
    let o = handle_op("prompt", &json!({"kind":"k","ontology":{"a":1},"task":"t"})).unwrap();
    assert!(o["prompt"]
        .as_str()
        .unwrap()
        .contains("FILES: none specified"));
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/r.json","subreceipt":{"any_field":[1,2]}}),
    )
    .unwrap();
    assert_eq!(o["data"]["any_field"], json!([1, 2]));
}
