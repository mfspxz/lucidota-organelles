use ref_runtime_caps::handle_op;
use serde_json::json;
#[test]
fn constants_exact() {
    let o = handle_op("constants", &json!({})).unwrap();
    assert_eq!(
        o,
        json!({
            "MAX_TEXT_CHARS":20000,"MAX_JSON_CHARS":8000,"MAX_LABELS":64,
            "MAX_SPANS":256,"MAX_ARRAY_ELEMS":2000000,"MAX_DB_ROWS":1000,
            "MAX_HIDDEN":512,"MAX_DIM":1024,"MAX_GA_DIM":32,
            "MAX_FLUID_SLOTS":256,"MAX_SUBSTEPS":512,"MAX_EVIDENCE_REFS":32,
            "MAX_REF_CHARS":256,"MAX_RATIONALE":512
        })
    );
}
#[test]
fn clamp_int_exact() {
    let o = handle_op(
        "clamp_int",
        &json!({"x":5,"lo":0,"hi":10,"name":"n"}),
    )
    .unwrap();
    assert_eq!(o["value"], json!(5));
    assert!(handle_op(
        "clamp_int",
        &json!({"x":11,"lo":0,"hi":10,"name":"n"})
    )
    .is_err());
    assert!(handle_op(
        "clamp_int",
        &json!({"x":5,"lo":10,"hi":0,"name":"n"})
    )
    .is_err());
    assert!(handle_op(
        "clamp_int",
        &json!({"x":5.5,"lo":0,"hi":10,"name":"n"})
    )
    .is_err());
    assert!(handle_op(
        "clamp_int",
        &json!({"x":5,"lo":0,"hi":10})
    )
    .is_err());
    assert!(handle_op(
        "clamp_int",
        &json!({"x":5,"lo":0,"hi":10,"name":7})
    )
    .is_err());
}
#[test]
fn cap_text_exact() {
    let o = handle_op(
        "cap_text",
        &json!({"s":"aé😀b","limit":2}),
    )
    .unwrap();
    assert_eq!(o["text"], json!("aé"));
    assert_eq!(o["truncated"], json!(true));
    let o = handle_op("cap_text", &json!({"s":"ab","limit":5})).unwrap();
    assert_eq!(o["text"], json!("ab"));
    assert_eq!(o["truncated"], json!(false));
    let o = handle_op("cap_text", &json!({"s":null})).unwrap();
    assert_eq!(o["text"], json!(""));
    assert_eq!(o["truncated"], json!(false));
    let o = handle_op("cap_text", &json!({"s":"ab","limit":0})).unwrap();
    assert_eq!(o["text"], json!(""));
    assert_eq!(o["truncated"], json!(true));
}
#[test]
fn bounded_payload_exact() {
    let o = handle_op(
        "bounded_payload",
        &json!({"payload":{"b":1,"a":"é","x":0.00001,"z":-0.0}}),
    )
    .unwrap();
    assert_eq!(
        o["text"],
        json!("{\"a\": \"\\u00e9\", \"b\": 1, \"x\": 1e-05, \"z\": -0.0}")
    );
    assert_eq!(o["truncated"], json!(false));
    let o = handle_op(
        "bounded_payload",
        &json!({"payload":{"a":1},"max_chars":4}),
    )
    .unwrap();
    assert_eq!(o["text"], json!("{\"a\""));
    assert_eq!(o["truncated"], json!(true));
    let o = handle_op("bounded_payload", &json!({"payload":[]})).unwrap();
    assert_eq!(o["text"], json!("{}"));
}
#[test]
fn cap_and_bounded_malformed_rejected() {
    assert!(handle_op("cap_text", &json!({})).is_err());
    for s in [json!(7), json!(true), json!({"a":1}), json!(["a"])] {
        assert!(
            handle_op("cap_text", &json!({"s":s})).is_err(),
            "s={s}"
        );
    }
    for limit in [json!("3"), json!(2.5), json!(true), json!(-1), json!(20001)] {
        assert!(
            handle_op("cap_text", &json!({"s":"abc","limit":limit})).is_err(),
            "limit={limit}"
        );
    }
    assert!(handle_op("bounded_payload", &json!({})).is_err());
    for mc in [json!("4"), json!(2.5), json!(true), json!(-1), json!(8001)] {
        assert!(
            handle_op(
                "bounded_payload",
                &json!({"payload":{"a":1},"max_chars":mc})
            )
            .is_err(),
            "max_chars={mc}"
        );
    }
}
#[test]
fn array_budget_exact_and_malformed() {
    let o = handle_op(
        "array_budget",
        &json!({"sizes":[3,4],"max_elems":10}),
    )
    .unwrap();
    assert_eq!(o["total"], json!(7));
    assert_eq!(o["ok"], json!(true));
    let o = handle_op("array_budget", &json!({"sizes":[]})).unwrap();
    assert_eq!(o["total"], json!(0));
    assert!(handle_op(
        "array_budget",
        &json!({"sizes":[6,5],"max_elems":10})
    )
    .is_err());
    for sizes in [
        json!([3, "4"]),
        json!([3, -1]),
        json!([3, 2.5]),
        json!([3, true]),
        json!([3, null]),
    ] {
        assert!(
            handle_op("array_budget", &json!({"sizes":sizes})).is_err(),
            "sizes={sizes}"
        );
    }
    for mc in [json!("10"), json!(2.5), json!(true), json!(-1), json!(2000001)] {
        assert!(
            handle_op(
                "array_budget",
                &json!({"sizes":[1],"max_elems":mc})
            )
            .is_err(),
            "max_elems={mc}"
        );
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
