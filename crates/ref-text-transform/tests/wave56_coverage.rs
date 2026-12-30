// Wave56: ref-text-transform (9 tests / 166 LOC at wave start).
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
        call(json!({"text":"Hi There","mode":"upper"})).unwrap()["result"],
        json!("HI THERE")
    );
    assert_eq!(
        call(json!({"text":"","mode":"words"})).unwrap()["result"],
        json!(0)
    );
    assert_eq!(
        call(json!({"text":"a\nb\n","mode":"lines"})).unwrap()["result"],
        json!(2)
    );
    assert_eq!(
        call(json!({"text":"  x  ","mode":"trim"})).unwrap()["result"],
        json!("x")
    );
    assert_eq!(
        call(json!({"text":"Hello, World!","mode":"slug"})).unwrap()["result"],
        json!("hello-world")
    );
}

#[test]
fn unknown_fields_rejected() {
    for bad in [
        json!({"text":"x","mode":"upper","extra":1}),
        json!({"text":"x","mode":"upper","locale":"tr"}),
        json!({"text":"x","mode":"reverse","grapheme":true}),
        json!({"text":"x","mode":"slug","separator":"_"}),
    ] {
        assert!(call(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn typo_fields_not_silently_ignored() {
    // Caller thinks they set the mode/text under a typo'd key.
    for bad in [
        json!({"text":"x","mode":"upper","modes":"lower"}),
        json!({"text":"x","mode":"upper","texts":"y"}),
        json!({"text":"x","mode":"upper","Mode":"lower"}),
        json!({"text":"x","mode":"upper"," mode":"lower"}),
    ] {
        assert!(call(bad.clone()).is_err(), "{bad}");
    }
    // Host path refuses too.
    let h = Host::new();
    h.register(ref_text_transform::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    assert!(h
        .call(
            &ctx,
            "tt",
            "transform",
            json!({"text":"x","mode":"upper","locale":"tr"})
        )
        .is_err());
}

#[test]
fn lines_counts_cr_and_crlf_terminators() {
    assert_eq!(
        call(json!({"text":"a\rb\rc","mode":"lines"})).unwrap()["result"],
        json!(3)
    );
    assert_eq!(
        call(json!({"text":"a\r\nb\r\nc","mode":"lines"})).unwrap()["result"],
        json!(3)
    );
    assert_eq!(
        call(json!({"text":"a\r\n","mode":"lines"})).unwrap()["result"],
        json!(1)
    );
    assert_eq!(
        call(json!({"text":"a\nb\rc\r\nd","mode":"lines"})).unwrap()["result"],
        json!(4)
    );
    assert_eq!(
        call(json!({"text":"","mode":"lines"})).unwrap()["result"],
        json!(0)
    );
}

#[test]
fn trim_strips_bom_and_zero_width_space() {
    assert_eq!(
        call(json!({"text":"\u{feff}hello\u{feff}","mode":"trim"})).unwrap()["result"],
        json!("hello")
    );
    assert_eq!(
        call(json!({"text":"\u{200b} x \u{200b}","mode":"trim"})).unwrap()["result"],
        json!("x")
    );
    // Interior zero-width characters are preserved.
    assert_eq!(
        call(json!({"text":"a\u{200b}b","mode":"trim"})).unwrap()["result"],
        json!("a\u{200b}b")
    );
}

#[test]
fn manifest_schema_closed_to_extra_fields() {
    let m = ref_text_transform::organelle().manifest();
    assert_eq!(m.contracts.len(), 1);
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}
