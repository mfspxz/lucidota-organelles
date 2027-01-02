//! Wave158 coverage (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_text_transform::organelle().handle(
        &CallContext::new("t", vec![]),
        &*Host::new(),
        "transform",
        input,
    )
}
fn result(mode: &str, text: &str) -> Value {
    call(json!({"text": text, "mode": mode})).unwrap()["result"].clone()
}
#[test]
fn valid_semantics_preserved_wave158() {
    assert_eq!(result("upper", "hi"), json!("HI"));
    assert_eq!(result("slug", "Hello,  World!"), json!("hello-world"));
    assert_eq!(result("words", "a b  c"), json!(3));
    assert_eq!(result("words", "a\u{200d}b c"), json!(2));
    assert_eq!(result("trim", "  x  "), json!("x"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let m =
        call(json!({"text": "x", "mode": format!("upper\u{e0100}\u{3164}{}", "y".repeat(100))}))
            .unwrap_err()
            .message;
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}'),
        "leaked {m:?}"
    );
    assert!(m.contains('\u{2026}'), "no marker {m}");
    // Trim strips extended invisibles at the edges.
    assert_eq!(result("trim", "\u{e0100}\u{3164}x\u{2800}"), json!("x"));
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call(json!({"text": "x"})).unwrap_err().message;
    assert!(m.contains("mode") && m.contains("missing"), "{m}");
    let m = call(json!({"text": "x", "mode": null}))
        .unwrap_err()
        .message;
    assert!(m.contains("mode") && m.contains("null"), "{m}");
    let m = call(json!({"text": "x", "mode": 1})).unwrap_err().message;
    assert!(m.contains("mode") && m.contains("number"), "{m}");
    let m = call(json!({"mode": "upper"})).unwrap_err().message;
    assert!(m.contains("text") && m.contains("missing"), "{m}");
    let m = call(json!({"text": null, "mode": "upper"}))
        .unwrap_err()
        .message;
    assert!(m.contains("text") && m.contains("null"), "{m}");
    let m = call(json!({"text": ["x"], "mode": "upper"}))
        .unwrap_err()
        .message;
    assert!(m.contains("text") && m.contains("array"), "{m}");
}
#[test]
fn non_object_and_core_words_and_char_cap() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
    ] {
        let m = call(v).unwrap_err().message;
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // Core: words glued across extended invisibles while trim
    // stripped them — the two modes disagreed.
    assert_eq!(result("words", "a\u{3164}b"), json!(2));
    assert_eq!(result("words", "a\u{e0100}b c"), json!(3));
    assert_eq!(result("words", "a\u{2060}b"), json!(1));
    // Core: schema maxLength counts chars; byte cap refused
    // schema-valid multibyte text (600k chars = 1.2MB).
    let big = "é".repeat(600_000);
    assert!(call(json!({"text": big, "mode": "words"})).is_ok());
    let too = "é".repeat(1_000_001);
    let m = call(json!({"text": too, "mode": "words"}))
        .unwrap_err()
        .message;
    assert!(m.contains("chars"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_text_transform::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "characters"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_text_content_stays_data() {
    // Invisibles inside text are data for upper/reverse, not refused.
    assert_eq!(result("upper", "a\u{e0100}b"), json!("A\u{e0100}B"));
    assert_eq!(result("lines", "a\nb"), json!(2));
    assert_eq!(result("words", "a\u{2800}b"), json!(2));
}
