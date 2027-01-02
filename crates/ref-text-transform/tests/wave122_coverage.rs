// Wave122: ref-text-transform (21 tests at wave start).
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
fn valid_semantics_preserved() {
    assert_eq!(result("upper", "straße"), json!("STRASSE"));
    assert_eq!(result("slug", "Hello,  World!"), json!("hello-world"));
    assert_eq!(result("words", "a b  c"), json!(3));
    assert_eq!(result("lines", "a\nb\nc"), json!(3));
    assert_eq!(result("trim", "  x  "), json!("x"));
    // Reverse is char-wise by pinned semantics (wave27).
    assert_eq!(result("reverse", "a\u{301}b"), json!("b\u{301}a"));
}

#[test]
fn defect_echo_invisible_lookalikes_and_unmarked_truncation() {
    let mut inp = json!({"text": "x", "mode": "upper"});
    inp["f\u{202e}ield\u{200b}"] = json!(1);
    let e = call(inp).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && !e.message.contains('\u{200b}'),
        "invisible echo: {:?}",
        e.message
    );
    let e =
        call(json!({"text": "x", "mode": format!("m\u{2066}{}", "x".repeat(100))})).unwrap_err();
    assert!(!e.message.contains('\u{2066}'), "bidi isolate echo");
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
}

#[test]
fn defect_input_errors_failed_not_rejected() {
    // Schema-class input errors were "failed" (organelle failure)
    // instead of "rejected" (bad input), unlike sibling organelles.
    let mut inp = json!({"text": "x", "mode": "upper"});
    inp["extra"] = json!(1);
    assert_eq!(call(inp).unwrap_err().code, "rejected");
    assert_eq!(
        call(json!({"text": "x", "mode": "nope"})).unwrap_err().code,
        "rejected"
    );
    assert_eq!(call(json!({"mode": "upper"})).unwrap_err().code, "rejected");
    assert_eq!(call(json!({"text": "x"})).unwrap_err().code, "rejected");
    let e = ref_text_transform::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "nope",
            json!({}),
        )
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn defect_lines_misses_vt_ff_terminators() {
    // VT (U+000B) and FF (U+000C) are line terminators
    // (splitlines class); count_lines only knew LF/CR/CRLF and
    // the Unicode separators added in wave89.
    assert_eq!(result("lines", "a\u{b}b"), json!(2));
    assert_eq!(result("lines", "a\u{c}b\u{c}"), json!(2));
    assert_eq!(result("lines", "a\u{b}\u{c}b"), json!(3));
}

#[test]
fn defect_trim_leaves_invisible_padding() {
    // Trim stripped BOM/ZWSP (wave56) but left the rest of the
    // canonical invisible set as edge padding.
    assert_eq!(
        result("trim", "\u{2060}\u{00ad}x\u{061c}\u{180e}"),
        json!("x")
    );
    assert_eq!(result("trim", "\u{202e}x\u{2066}"), json!("x"));
    // Interior invisibles are content and stay.
    assert_eq!(result("trim", " a\u{2060}b "), json!("a\u{2060}b"));
}

#[test]
fn defect_slug_combining_marks_and_joiners_split_words() {
    // A combining mark became a slug separator, so decomposed
    // "résumé" slugged differently from its letters; a word
    // joiner (whose purpose is joining) also split the slug.
    assert_eq!(result("slug", "re\u{301}sume\u{301}"), json!("resume"));
    assert_eq!(result("slug", "cafe\u{301}"), json!("cafe"));
    assert_eq!(result("slug", "a\u{2060}b"), json!("ab"));
    // Guard arm: joiners do not split words either.
    assert_eq!(result("words", "a\u{200d}b c"), json!(2));
    assert_eq!(result("words", "a\u{2060}b"), json!(1));
}
