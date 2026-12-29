use ref_gliner_fallback::handle_op;
use serde_json::json;

#[test]
fn literal_exact_offsets() {
    let out = handle_op(
        "literal",
        &json!({"text": "KORPUS korpus KORPUSX xKORPUS", "labels": ["KORPUS"]}),
    )
    .unwrap();
    let spans = out["spans"].as_array().unwrap();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0]["start"], json!(0));
    assert_eq!(spans[0]["end"], json!(6));
    assert_eq!(spans[0]["text"], json!("KORPUS"));
    assert_eq!(spans[1]["start"], json!(7));
    assert_eq!(spans[1]["end"], json!(13));
    assert_eq!(spans[1]["text"], json!("korpus"));
    assert_eq!(spans[0]["backend"], json!("literal_fallback_no_gliner"));
    // " / " variant candidate: label "Paladin / God-Mode" matches "Paladin God-Mode".
    let out = handle_op(
        "literal",
        &json!({"text": "a Paladin God-Mode b", "labels": ["Paladin / God-Mode"]}),
    )
    .unwrap();
    let spans = out["spans"].as_array().unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0]["start"], json!(2));
    assert_eq!(spans[0]["end"], json!(18));
    assert_eq!(spans[0]["label"], json!("Paladin / God-Mode"));
}

#[test]
fn literal_case_sensitive_and_strict() {
    let out = handle_op(
        "literal",
        &json!({"text": "KORPUS korpus", "labels": ["KORPUS"], "case_sensitive": true}),
    )
    .unwrap();
    assert_eq!(out["spans"].as_array().unwrap().len(), 1);
    // Mistyped case_sensitive must not silently become false.
    assert!(handle_op(
        "literal",
        &json!({"text": "korpus", "labels": ["KORPUS"], "case_sensitive": "true"})
    )
    .is_err());
    // Blank / duplicate labels rejected, not silently skipped/deduped.
    assert!(handle_op("literal", &json!({"text": "x", "labels": [" "]})).is_err());
    assert!(handle_op(
        "literal",
        &json!({"text": "KORPUS", "labels": ["KORPUS", "KORPUS"]})
    )
    .is_err());
    // Label count cap (extract truncates at 64; explicit literal rejects).
    let many: Vec<String> = (0..65).map(|i| format!("L{i}")).collect();
    assert!(handle_op("literal", &json!({"text": "x", "labels": many})).is_err());
    // Text cap: literal scan is quadratic-class; >20000 chars rejected
    // (extract truncates+labels instead).
    let big = "a".repeat(20001);
    assert!(handle_op("literal", &json!({"text": big, "labels": ["KORPUS"]})).is_err());
}

#[test]
fn code_fallback_exact_and_filter_strict() {
    let code = "class FooError(Exception):\n    def bar(self):\n        return 1\n";
    let out = handle_op("code_fallback", &json!({"text": code})).unwrap();
    let spans = out["spans"].as_array().unwrap();
    let has = |label: &str, start: u64, end: u64, text: &str| {
        spans.iter().any(|s| {
            s["label"] == json!(label)
                && s["start"] == json!(start)
                && s["end"] == json!(end)
                && s["text"] == json!(text)
        })
    };
    assert!(has("CLASS_DEFINITION", 6, 14, "FooError"), "{spans:?}");
    assert!(has("ERROR_EXCEPTION_TYPE", 6, 14, "FooError"), "{spans:?}");
    assert!(has("FUNCTION_DEFINITION", 35, 38, "bar"), "{spans:?}");
    // Label filter keeps only requested labels.
    let out = handle_op(
        "code_fallback",
        &json!({"text": code, "labels": ["FUNCTION_DEFINITION"]}),
    )
    .unwrap();
    let spans = out["spans"].as_array().unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0]["text"], json!("bar"));
    // Mistyped filter must not bypass (string) or silently empty ([42]).
    assert!(handle_op(
        "code_fallback",
        &json!({"text": code, "labels": "FUNCTION_DEFINITION"})
    )
    .is_err());
    assert!(handle_op("code_fallback", &json!({"text": code, "labels": [42]})).is_err());
    assert!(handle_op("code_fallback", &json!({"text": code, "labels": [""]})).is_err());
    let big = "a".repeat(20001);
    assert!(handle_op("code_fallback", &json!({"text": big})).is_err());
}

#[test]
fn parse_labels_exact_defaults_strict() {
    let out = handle_op("parse_labels", &json!({})).unwrap();
    let labels = out["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 20);
    assert_eq!(labels[0], json!("Operator"));
    let out = handle_op("parse_labels", &json!({"raw": ""})).unwrap();
    assert_eq!(out["labels"].as_array().unwrap().len(), 20);
    let out = handle_op("parse_labels", &json!({"raw": " A, B ,,C "})).unwrap();
    assert_eq!(out["labels"], json!(["A", "B", "C"]));
    // Present-but-mistyped raw must not silently substitute defaults.
    assert!(handle_op("parse_labels", &json!({"raw": 42})).is_err());
    assert!(handle_op("parse_labels", &json!({"raw": ["A"]})).is_err());
    // Present raw with no actual labels is malformed, not an empty label set.
    assert!(handle_op("parse_labels", &json!({"raw": " , ,"})).is_err());
}

#[test]
fn extract_exact_envelope() {
    let out = handle_op(
        "extract",
        &json!({"text": "KORPUS and DIOGENES", "labels": ["KORPUS"]}),
    )
    .unwrap();
    assert_eq!(out["span_count"], json!(1));
    assert_eq!(out["backend"], json!("literal_fallback_no_gliner"));
    assert_eq!(
        out["text_sha256"],
        json!("ae2db2888426fd86accae816bc9b0116e602d48596ec483fe9caa59b1e4df8af")
    );
    assert_eq!(out["text_length"], json!(19));
    assert_eq!(out["text_truncated"], json!(false));
    assert_eq!(out["labels"], json!(["KORPUS"]));
    // Absent/empty labels -> defaults preserved.
    let out = handle_op("extract", &json!({"text": "KORPUS"})).unwrap();
    assert_eq!(out["labels"].as_array().unwrap().len(), 20);
    assert_eq!(out["span_count"], json!(1));
    let out = handle_op("extract", &json!({"text": "KORPUS", "labels": []})).unwrap();
    assert_eq!(out["labels"].as_array().unwrap().len(), 20);
    // no_fallback true: labelled empty result.
    let out = handle_op(
        "extract",
        &json!({"text": "KORPUS", "labels": ["KORPUS"], "no_fallback": true}),
    )
    .unwrap();
    assert_eq!(out["span_count"], json!(0));
    assert_eq!(out["backend"], json!("gliner_missing_or_model_unspecified"));
    // Model backend rejected (labelled fallback only).
    assert!(handle_op("extract", &json!({"text": "x", "model": "gliner"})).is_err());
}

#[test]
fn extract_mistyped_fields_rejected() {
    // Mistyped labels must not silently substitute the default label set.
    assert!(handle_op("extract", &json!({"text": "KORPUS", "labels": "KORPUS"})).is_err());
    assert!(handle_op("extract", &json!({"text": "KORPUS", "labels": [42]})).is_err());
    assert!(handle_op("extract", &json!({"text": "KORPUS", "labels": [" "]})).is_err());
    assert!(handle_op(
        "extract",
        &json!({"text": "KORPUS", "labels": ["KORPUS", "KORPUS"]})
    )
    .is_err());
    // no_fallback "true" must not run the fallback anyway.
    assert!(handle_op(
        "extract",
        &json!({"text": "KORPUS", "labels": ["KORPUS"], "no_fallback": "true"})
    )
    .is_err());
    assert!(handle_op("extract", &json!({"text": "KORPUS", "availability": 42})).is_err());
    assert!(handle_op("extract", &json!({"text": "KORPUS", "availability": " "})).is_err());
    assert!(handle_op("extract", &json!({"text": "KORPUS", "generated_at": 42})).is_err());
    // Valid generated_at string passes through.
    let out = handle_op(
        "extract",
        &json!({"text": "KORPUS", "generated_at": "2026-12-29T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(out["generated_at"], json!("2026-12-29T00:00:00Z"));
}
