use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_text_transform::organelle().handle(&CallContext::new("t", vec![]), &*h, "transform", input)
}
#[test]
fn exact_unicode_and_slug() {
    assert_eq!(
        call(json!({"text":"straße","mode":"upper"})).unwrap()["result"],
        json!("STRASSE")
    );
    assert_eq!(
        call(json!({"text":"İ","mode":"lower"})).unwrap()["result"],
        json!("i̇")
    );
    assert_eq!(
        call(json!({"text":"  Héllo,  World--42! ","mode":"slug"})).unwrap()["result"],
        json!("h-llo-world-42")
    );
    assert_eq!(
        call(json!({"text":"a\u{301}b","mode":"reverse"})).unwrap()["result"],
        json!("b\u{301}a")
    );
}
#[test]
fn words_lines_trim_edges() {
    assert_eq!(
        call(json!({"text":"","mode":"words"})).unwrap()["result"],
        json!(0)
    );
    assert_eq!(
        call(json!({"text":" a\t b\n c ","mode":"words"})).unwrap()["result"],
        json!(3)
    );
    assert_eq!(
        call(json!({"text":"","mode":"lines"})).unwrap()["result"],
        json!(0)
    );
    assert_eq!(
        call(json!({"text":"a\nb\n","mode":"lines"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"\u{00a0}x\u{2003}","mode":"trim"})).unwrap()["result"],
        json!("x")
    );
}
#[test]
fn missing_or_mistyped_text_rejected() {
    for i in [
        json!({"mode":"upper"}),
        json!({"text":123,"mode":"upper"}),
        json!({"text":null,"mode":"upper"}),
        json!({"text":true,"mode":"upper"}),
        json!(["x"]),
    ] {
        assert!(call(i.clone()).is_err(), "{i}");
    }
    // explicit empty text is valid and preserved
    assert_eq!(
        call(json!({"text":"","mode":"upper"})).unwrap()["result"],
        json!("")
    );
}
#[test]
fn missing_or_mistyped_mode_rejected() {
    for i in [
        json!({"text":"x"}),
        json!({"text":"x","mode":1}),
        json!({"text":"x","mode":null}),
        json!({"text":"x","mode":"UPPER"}),
    ] {
        assert!(call(i.clone()).is_err(), "{i}");
    }
}
#[test]
fn huge_text_rejected() {
    let big = "x".repeat(1_000_001);
    assert!(call(json!({"text":big,"mode":"upper"})).is_err());
    let ok = "x".repeat(1_000_000);
    assert!(call(json!({"text":ok,"mode":"words"})).is_ok());
}
#[test]
fn unknown_op_not_found() {
    let h = Host::new();
    let e = ref_text_transform::organelle()
        .handle(&CallContext::new("t", vec![]), &*h, "nope", json!({}))
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}
