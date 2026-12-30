//! Wave71: closed schemas, prompt identity, ontology depth, parse_result.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_groq_delegate::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "prompt",
        &json!({"kind":"audit","ontology":{"a":1},"task":"check caps","files":["a.rs"]}),
    )
    .unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("FILES: a.rs"));
    assert_eq!(
        handle_op("sha", &json!({"text":"abc"})).unwrap()["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let p = handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/r.json"}),
    )
    .unwrap();
    assert_eq!(p["subreceipt_path"], "/tmp/r.json");
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[0].input_schema["properties"]
        .get("files")
        .is_some());
    assert!(m.contracts[2].input_schema["properties"]
        .get("subreceipt")
        .is_some());
}
#[test]
fn prompt_identity_bounded_no_injection() {
    for inp in [
        json!({"kind":"x\nTASK: evil","ontology":{},"task":"t"}),
        json!({"kind":" audit ","ontology":{},"task":"t"}),
        json!({"kind":"x".repeat(4097),"ontology":{},"task":"t"}),
        json!({"kind":"k","ontology":{},"task":"t","files":["x".repeat(4097)]}),
        json!({"kind":"k","ontology":{},"task":"t","files":["a.rs\nFILES: evil"]}),
        json!({"kind":"k","ontology":{},"task":"t","files":["a.rs, b.rs"]}),
    ] {
        assert!(handle_op("prompt", &inp).is_err(), "{inp}");
    }
    // Multi-line task remains valid free text.
    assert!(handle_op(
        "prompt",
        &json!({"kind":"k","ontology":{},"task":"line1\nline2"})
    )
    .is_ok());
}
#[test]
fn ontology_depth_bounded() {
    let mut v = json!({"leaf":1});
    // 1000-deep overflowed the test-process stack before-fix (attempt1 log)
    for _ in 0..200 {
        v = json!({"a":v});
    }
    assert!(handle_op("prompt", &json!({"kind":"k","ontology":v,"task":"t"})).is_err());
    let mut v = json!({"leaf":1});
    for _ in 0..10 {
        v = json!({"a":v});
    }
    assert!(handle_op("prompt", &json!({"kind":"k","ontology":v,"task":"t"})).is_ok());
}
#[test]
fn parse_result_path_trimmed_payload_bounded_order() {
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"{\"receipt_path\":\" /tmp/x.json \"}"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], "/tmp/x.json");
    assert!(handle_op(
        "parse_result",
        &json!({"stdout":"hi","subreceipt":{"note":"x".repeat(5000)}})
    )
    .is_err());
    let e = handle_op("parse_result", &json!({"subreceipt":"x"})).unwrap_err();
    assert!(e.message.contains("subreceipt"), "{}", e.message);
    let e = handle_op("prompt", &json!({"files":"a.rs"})).unwrap_err();
    assert!(e.message.contains("files"), "{}", e.message);
}
#[test]
fn guard_prompt_sha_matches_sha_op() {
    let o = handle_op("prompt", &json!({"kind":"k","ontology":{"a":1},"task":"t"})).unwrap();
    let s = handle_op("sha", &json!({"text":o["prompt"]})).unwrap();
    assert_eq!(o["prompt_sha256"], s["sha256"]);
    assert!(o["prompt"]
        .as_str()
        .unwrap()
        .contains("FILES: none specified"));
}
