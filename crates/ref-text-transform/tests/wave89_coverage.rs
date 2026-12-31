// Wave89: ref-text-transform (15 tests at wave start).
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
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        call(json!({"text":"a b","mode":"words"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"a\nb","mode":"lines"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"Hi","mode":"upper"})).unwrap()["result"],
        json!("HI")
    );
}
#[test]
fn error_echoes_bounded_and_masked() {
    let big = "x".repeat(5000);
    let h = Host::new();
    let e = ref_text_transform::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            &format!("op{big}\u{1b}[31m"),
            json!({}),
        )
        .unwrap_err();
    assert!(e.message.len() <= 128, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{1b}'));
    let mut inp = json!({"text":"x","mode":"upper"});
    inp[format!("f{big}")] = json!(1);
    let e = call(inp).unwrap_err();
    assert!(e.message.len() <= 128, "field echo {}", e.message.len());
    let e = call(json!({"text":"x","mode":format!("m{big}\u{0}")})).unwrap_err();
    assert!(e.message.len() <= 128, "mode echo {}", e.message.len());
    assert!(!e.message.contains('\u{0}'));
}
#[test]
fn words_split_on_bom_and_zero_width_space() {
    // trim already treats BOM/ZWSP as padding; words must agree they separate.
    assert_eq!(
        call(json!({"text":"a\u{feff}b","mode":"words"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"a\u{200b}b c","mode":"words"})).unwrap()["result"],
        json!(3)
    );
    assert_eq!(
        call(json!({"text":"\u{feff}\u{200b}","mode":"words"})).unwrap()["result"],
        json!(0)
    );
}
#[test]
fn lines_count_unicode_line_separators() {
    assert_eq!(
        call(json!({"text":"a\u{2028}b\u{2029}c","mode":"lines"})).unwrap()["result"],
        json!(3)
    );
    assert_eq!(
        call(json!({"text":"a\u{85}b","mode":"lines"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"a\u{2028}","mode":"lines"})).unwrap()["result"],
        json!(1)
    );
}
#[test]
fn manifest_schema_declares_text_bound() {
    let m = ref_text_transform::organelle().manifest();
    let s = &m.contracts[0].input_schema;
    assert_eq!(s["additionalProperties"], json!(false));
    assert_eq!(s["properties"]["text"]["maxLength"], json!(1_000_000));
    assert_eq!(s["properties"]["mode"]["maxLength"], json!(16));
}
#[test]
fn mistyped_or_unknown_mode_not_masked_by_oversized_text() {
    let big = "x".repeat(1_000_001);
    let e = call(json!({"text":big,"mode":123})).unwrap_err();
    assert!(e.message.contains("mode"), "{}", e.message);
    let big = "x".repeat(1_000_001);
    let e = call(json!({"text":big,"mode":"nope"})).unwrap_err();
    assert!(e.message.contains("mode"), "{}", e.message);
}
