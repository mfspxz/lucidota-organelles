// Wave56: ref-json-validate (9 tests / 182 LOC at wave start).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};

fn direct(input: Value) -> Value {
    ref_json_validate::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "validate",
            input,
        )
        .unwrap()
}
fn vv(value: Value, schema: Value) -> Value {
    direct(json!({"value": value, "schema": schema}))
}

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        vv(json!(3), json!({"type":"integer","minimum":2}))["valid"],
        json!(true)
    );
    assert_eq!(vv(json!("anything"), json!({}))["valid"], json!(true));
    assert_eq!(
        vv(json!(null), json!({"type":"null"}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(
            json!({"a":"x"}),
            json!({"type":"object","additionalProperties":{"type":"string"}})
        )["valid"],
        json!(true)
    );
    assert_eq!(
        vv(
            json!("abc"),
            json!({"type":"string","minLength":2,"maxLength":5})
        )["valid"],
        json!(true)
    );
    assert_eq!(
        vv(
            json!([1, 2]),
            json!({"type":"array","minItems":1,"maxItems":3})
        )["valid"],
        json!(true)
    );
}

#[test]
fn unknown_top_level_fields_invalid() {
    for bad in [
        json!({"value":1,"schema":{"type":"integer"},"extra":1}),
        json!({"value":1,"schema":{"type":"integer"},"strict":true}),
        json!({"value":1,"schema":{"type":"integer"},"values":2}),
    ] {
        let out = direct(bad.clone());
        assert_eq!(out["valid"], json!(false), "{bad} -> {out}");
        assert!(!out["errors"].as_array().unwrap().is_empty());
    }
}

#[test]
fn mistyped_length_and_item_keywords_not_silently_unenforced() {
    // Mistyped keyword values were ignored by both the shape probe and
    // the runtime checker: the declared constraint enforced nothing.
    for schema in [
        json!({"type":"string","minLength":"5"}),
        json!({"type":"string","minLength":-1}),
        json!({"type":"string","minLength":1.5}),
        json!({"type":"string","maxLength":true}),
        json!({"type":"array","minItems":"2"}),
        json!({"type":"array","maxItems":-1}),
        json!({"type":"object","properties":{"a":{"type":"string","minLength":"5"}}}),
        json!({"type":"array","items":{"type":"string","maxLength":"1"}}),
        json!({"type":"object","additionalProperties":{"type":"string","minLength":"5"}}),
    ] {
        let value = if schema["type"] == json!("array") {
            json!(["x"])
        } else if schema["type"] == json!("object") {
            json!({"a":"x"})
        } else {
            json!("x")
        };
        let out = vv(value, schema.clone());
        assert_eq!(out["valid"], json!(false), "schema={schema} out={out}");
    }
    // Contradictory item bounds are a malformed schema.
    let out = vv(
        json!([1]),
        json!({"type":"array","minItems":3,"maxItems":1}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
}

#[test]
fn duplicate_required_and_enum_entries_invalid() {
    let out = vv(
        json!({"a":1}),
        json!({"type":"object","required":["a","a"]}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
    let out = vv(json!(1), json!({"enum":[1,1]}));
    assert_eq!(out["valid"], json!(false), "{out}");
    let out = vv(json!("a"), json!({"enum":["a","b","a"]}));
    assert_eq!(out["valid"], json!(false), "{out}");
    // Distinct entries remain valid.
    assert_eq!(
        vv(
            json!({"a":1,"b":2}),
            json!({"type":"object","required":["a","b"]})
        )["valid"],
        json!(true)
    );
    assert_eq!(vv(json!(1), json!({"enum":[1,2]}))["valid"], json!(true));
}

#[test]
fn pattern_and_string_byte_budgets() {
    // A huge pattern is recompiled per checked string; cap it.
    let big_pattern = "a".repeat(100_000);
    let out = vv(json!("aaa"), json!({"type":"string","pattern":big_pattern}));
    assert_eq!(out["valid"], json!(false), "huge pattern accepted");
    // Node caps counted nodes, not bytes: a multi-MB string sailed through.
    let big_string = "x".repeat(2_000_000);
    let out = vv(json!(big_string), json!({"type":"string"}));
    assert_eq!(out["valid"], json!(false), "huge string accepted");
    // Ordinary pattern/string still valid.
    assert_eq!(
        vv(
            json!("abc123"),
            json!({"type":"string","pattern":"^[a-z]+[0-9]+$"})
        )["valid"],
        json!(true)
    );
}

#[test]
fn numeric_equality_across_int_float_and_negative_zero() {
    // JSON numbers compare by value: 1 == 1.0, -0.0 == 0.
    assert_eq!(
        vv(json!(1.0), json!({"type":"integer"}))["valid"],
        json!(true)
    );
    assert_eq!(vv(json!(1), json!({"enum":[1.0]}))["valid"], json!(true));
    assert_eq!(vv(json!(1.0), json!({"enum":[1]}))["valid"], json!(true));
    assert_eq!(vv(json!(-0.0), json!({"const":0}))["valid"], json!(true));
    assert_eq!(vv(json!(0), json!({"enum":[-0.0]}))["valid"], json!(true));
    // Non-integral floats are still not integers; distinct values still differ.
    assert_eq!(
        vv(json!(1.5), json!({"type":"integer"}))["valid"],
        json!(false)
    );
    assert_eq!(vv(json!(2), json!({"enum":[1.0]}))["valid"], json!(false));
}
