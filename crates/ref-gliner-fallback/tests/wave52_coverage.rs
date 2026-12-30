use ref_gliner_fallback::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // extract truncates >64 labels and >20000 text (labelled); parse
    // defaults; code filter empty = no spans.
    let labels: Vec<String> = (0..70).map(|i| format!("L{i}")).collect();
    let out = handle_op("extract", &json!({"text":"x","labels":labels})).unwrap();
    assert_eq!(out["labels"].as_array().unwrap().len(), 64);
    let out = handle_op(
        "code_fallback",
        &json!({"text":"class Foo: pass","labels":[]}),
    )
    .unwrap();
    assert_eq!(out["spans"], json!([]));
    let out = handle_op("parse_labels", &json!({"raw":" A, B "})).unwrap();
    assert_eq!(out["labels"], json!(["A", "B"]));
}
#[test]
fn unknown_fields_and_op_status() {
    assert!(handle_op(
        "literal",
        &json!({"text":"KORPUS","labels":["KORPUS"],"case_sensitiv":true})
    )
    .is_err());
    assert!(handle_op("extract", &json!({"text":"x","no_fallbak":true})).is_err());
    assert!(handle_op("parse_labels", &json!({"raww":"A"})).is_err());
    assert!(handle_op("literal", &json!("x")).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn padded_and_case_duplicate_labels() {
    for bad in [
        json!({"text":"KORPUS","labels":[" KORPUS"]}),
        json!({"text":"KORPUS","labels":["KORPUS "]}),
        json!({"text":"KORPUS","labels":["KORPUS","korpus"]}),
        json!({"text":"KORPUS","labels":["KORPUS"," KORPUS "]}),
    ] {
        assert!(handle_op("literal", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("extract", &json!({"text":"x","labels":[" KORPUS"]})).is_err());
    assert!(handle_op("extract", &json!({"text":"x","labels":["KORPUS","korpus"]})).is_err());
    // parse_labels duplicates silently kept.
    assert!(handle_op("parse_labels", &json!({"raw":"A,B,A"})).is_err());
    assert!(handle_op("parse_labels", &json!({"raw":"A,a"})).is_err());
}
#[test]
fn code_filter_unknown_label_rejected() {
    // Typo'd filter label silently produced zero spans.
    assert!(handle_op(
        "code_fallback",
        &json!({"text":"class Foo: pass",
        "labels":["CLASS_DEFINITON"]})
    )
    .is_err());
    assert!(handle_op(
        "code_fallback",
        &json!({"text":"class Foo: pass",
        "labels":[" CLASS_DEFINITION"]})
    )
    .is_err());
    let out = handle_op(
        "code_fallback",
        &json!({"text":"class Foo: pass",
        "labels":["CLASS_DEFINITION"]}),
    )
    .unwrap();
    assert_eq!(out["spans"].as_array().unwrap().len(), 1);
}
#[test]
fn caps_label_length_and_raw() {
    let long = "L".repeat(257);
    assert!(handle_op("literal", &json!({"text":"x","labels":[long]})).is_err());
    let raw = (0..100_001).map(|_| "A").collect::<Vec<_>>().join(",");
    assert!(handle_op("parse_labels", &json!({"raw":raw})).is_err());
    // Literal span flood: extract caps 256; literal was unbounded.
    let text = "a b ".repeat(5000);
    assert!(handle_op("literal", &json!({"text":text,"labels":["a b"]})).is_err());
}
#[test]
fn extract_padded_envelope_fields() {
    assert!(handle_op("extract", &json!({"text":"x","availability":" err "})).is_err());
    assert!(handle_op("extract", &json!({"text":"x","generated_at":" t "})).is_err());
    let out = handle_op("extract", &json!({"text":"x","generated_at":null})).unwrap();
    assert_eq!(out["generated_at"], json!(null));
}
