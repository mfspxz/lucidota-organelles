use ref_gliner_fallback::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op(
        "literal",
        &json!({"text":"KORPUS korpus","labels":["KORPUS"]}),
    )
    .unwrap();
    assert_eq!(v["spans"].as_array().unwrap().len(), 2);
    let v = handle_op("extract", &json!({"text":"KORPUS"})).unwrap();
    assert_eq!(v["span_count"], json!(1));
    assert_eq!(v["labels"].as_array().unwrap().len(), 20);
    let v = handle_op("parse_labels", &json!({"raw":"A, B"})).unwrap();
    assert_eq!(v["labels"], json!(["A", "B"]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let lit = &m["contracts"][0]["input_schema"];
    for k in ["text", "labels", "case_sensitive"] {
        assert!(lit["properties"].get(k).is_some(), "{k}");
    }
    let ext = &m["contracts"][3]["input_schema"];
    for k in [
        "text",
        "labels",
        "model",
        "no_fallback",
        "availability",
        "generated_at",
    ] {
        assert!(ext["properties"].get(k).is_some(), "{k}");
    }
    let mut i = json!({"text":"x","labels":["A"]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("literal", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first82() {
    let e = handle_op(
        "literal",
        &json!({"text":"x","labels":[42],"case_sensitive":"yes"}),
    )
    .unwrap_err();
    assert!(e.message.contains("case_sensitive"), "{}", e.message);
    let e = handle_op(
        "extract",
        &json!({"text":"x","labels":[42],"no_fallback":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("no_fallback"), "{}", e.message);
    let e = handle_op(
        "extract",
        &json!({"text":"x","labels":[42],"availability":42}),
    )
    .unwrap_err();
    assert!(e.message.contains("availability"), "{}", e.message);
    let e = handle_op("code_fallback", &json!({"text":42,"labels":[42]})).unwrap_err();
    assert!(e.message.contains("labels"), "{}", e.message);
}
#[test]
fn identity_bounds_and_total_label_budget82() {
    // availability/generated_at identities were unbounded, controls allowed.
    assert!(handle_op(
        "extract",
        &json!({"text":"x","availability":"a".repeat(5000)})
    )
    .is_err());
    assert!(handle_op("extract", &json!({"text":"x","availability":"a\u{1}b"})).is_err());
    assert!(handle_op("extract", &json!({"text":"x","generated_at":"2026\u{1}"})).is_err());
    assert!(handle_op(
        "extract",
        &json!({"text":"x","generated_at":"g".repeat(5000)})
    )
    .is_err());
    // Extract labels were cloned and validated with no total budget before
    // the pinned 64-label truncation.
    let labels: Vec<String> = (0..5000)
        .map(|i| format!("L{i:04}{}", "x".repeat(240)))
        .collect();
    let e = handle_op("extract", &json!({"text":"x","labels":labels})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
#[test]
fn code_fallback_spans_capped82() {
    // literal caps spans at 4096 and extract truncates at 256, but
    // code_fallback returned unbounded spans from a 20000-char text.
    let text = "@a\n".repeat(5000);
    assert!(handle_op("code_fallback", &json!({"text":text})).is_err());
    let text = "@a\n".repeat(2000);
    let v = handle_op("code_fallback", &json!({"text":text})).unwrap();
    assert_eq!(v["spans"].as_array().unwrap().len(), 2000);
}
#[test]
fn pinned_truncations_and_defaults_guard82() {
    // Pinned: extract truncates labels to 64 and text to 20000 chars;
    // empty labels fall back to defaults; parse_labels raw "" defaults.
    let labels: Vec<String> = (0..100).map(|i| format!("L{i}")).collect();
    let v = handle_op("extract", &json!({"text":"x","labels":labels})).unwrap();
    assert_eq!(v["labels"].as_array().unwrap().len(), 64);
    let v = handle_op("extract", &json!({"text":"x".repeat(20001)})).unwrap();
    assert_eq!(v["text_truncated"], json!(true));
    assert_eq!(v["text_length"], json!(20000));
    let v = handle_op("extract", &json!({"text":"KORPUS","labels":[]})).unwrap();
    assert_eq!(v["labels"].as_array().unwrap().len(), 20);
    let v = handle_op("parse_labels", &json!({"raw":""})).unwrap();
    assert_eq!(v["labels"].as_array().unwrap().len(), 20);
    let v = handle_op("code_fallback", &json!({"text":"class Foo:","labels":[]})).unwrap();
    assert_eq!(v["spans"], json!([]));
}
