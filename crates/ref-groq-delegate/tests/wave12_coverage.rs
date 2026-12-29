use ref_groq_delegate::handle_op;
use serde_json::json;
#[test]
fn prompt_exact() {
    let o = handle_op(
        "prompt",
        &json!({"kind":"audit","ontology":{"a":1},"task":"check caps","files":["a.rs","b.rs"]}),
    )
    .unwrap();
    let expected = "You are a bounded LUCIDOTA Groq worker. Do exactly this audit slice, no repo mutation.\nONTOLOGY: {\"a\":1}\nTASK: check caps\nFILES: a.rs, b.rs\nRULES: local-first; no VRAM; no secrets; no completion claims without proof; keep answer terse.\nReturn JSON only: {\"summary\":\"\",\"findings\":[],\"commands_to_run\":[],\"safe_patch_plan\":[],\"blockers\":[],\"next_small_step\":\"\"}";
    assert_eq!(o["prompt"], json!(expected));
    assert_eq!(o["prompt_chars"], json!(359));
    assert_eq!(
        o["prompt_sha256"],
        json!("88864d7154c21afc6f92457c386c9f798fe6aacb5a9672be7f922013924c8ce7")
    );
    let o = handle_op(
        "prompt",
        &json!({"kind":"audit","ontology":{"a":1},"task":"t"}),
    )
    .unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("FILES: none specified"));
}
#[test]
fn prompt_ontology_serialization_exact() {
    let o = handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{"x":0.00001},"task":"t","files":[]}),
    )
    .unwrap();
    assert!(o["prompt"]
        .as_str()
        .unwrap()
        .contains("ONTOLOGY: {\"x\":1e-05}"));
    let o = handle_op(
        "prompt",
        &json!({"kind":"k","ontology":"{\"a\": 1}","task":"t"}),
    )
    .unwrap();
    assert!(o["prompt"]
        .as_str()
        .unwrap()
        .contains("ONTOLOGY: {\"a\": 1}"));
    let o = handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{"s":"\u{8}\u{c}"},"task":"t"}),
    )
    .unwrap();
    assert!(o["prompt"]
        .as_str()
        .unwrap()
        .contains("ONTOLOGY: {\"s\":\"\\b\\f\"}"));
}
#[test]
fn sha_exact() {
    let o = handle_op("sha", &json!({"text":"abc"})).unwrap();
    assert_eq!(
        o["sha256"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    let o = handle_op("sha", &json!({"text":""})).unwrap();
    assert_eq!(
        o["sha256"],
        json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    );
    assert!(handle_op("sha", &json!({"text":7})).is_err());
}
#[test]
fn parse_result_exact() {
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"noise\nRECEIPT_PATH= /tmp/r.json \n","subreceipt":{"summary":"done","extra":1}}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/r.json"));
    assert_eq!(o["data"]["summary"], json!("done"));
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"{\"visible_response\":{\"receipt_path\":\"/tmp/v.json\"},\"summary\":\"s\"}"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/v.json"));
    assert_eq!(o["data"]["summary"], json!("s"));
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"{\"report_path\":\"/tmp/p.json\"}"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/p.json"));
    let o = handle_op("parse_result", &json!({"stdout":"hello"})).unwrap();
    assert_eq!(o["subreceipt_path"], json!(null));
    assert_eq!(o["data"], json!({}));
}
#[test]
fn prompt_malformed_rejected() {
    let ok = json!({"kind":"k","ontology":{"a":1},"task":"t","files":["a.rs"]});
    for (k, v) in [
        ("files", json!("a.rs")),
        ("files", json!([1])),
        ("files", json!(null)),
        ("ontology", json!(null)),
        ("ontology", json!(7)),
        ("ontology", json!("not json")),
        ("ontology", json!("[1,2]")),
        ("task", json!("")),
        ("task", json!(7)),
        ("kind", json!("")),
        ("kind", json!(null)),
    ] {
        let mut inp = ok.clone();
        inp[k] = v;
        assert!(handle_op("prompt", &inp).is_err(), "{k}");
    }
    let mut inp = ok.clone();
    inp.as_object_mut().unwrap().remove("ontology");
    assert!(handle_op("prompt", &inp).is_err());
}
#[test]
fn parse_result_malformed_rejected() {
    assert!(handle_op("parse_result", &json!({})).is_err());
    assert!(handle_op("parse_result", &json!({"stdout":7})).is_err());
    assert!(handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/r.json","subreceipt":"x"})
    )
    .is_err());
    assert!(handle_op(
        "parse_result",
        &json!({"stdout":"hello","subreceipt":[1]})
    )
    .is_err());
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=\n{\"receipt_path\":\"/tmp/x.json\"}"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/x.json"));
    assert!(handle_op("nope", &json!({})).is_err());
}
