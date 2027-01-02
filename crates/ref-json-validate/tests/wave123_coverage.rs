// Wave123: ref-json-validate (21 tests at wave start).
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
        vv(
            json!({"a": [1, 2]}),
            json!({"type":"object","required":["a"],"additionalProperties":false,"properties":{"a":{"type":"array","items":{"type":"integer"}}}})
        )["valid"],
        json!(true)
    );
    assert_eq!(
        vv(
            json!("abc"),
            json!({"type":"string","minLength":2,"maxLength":3,"pattern":"^a"})
        )["valid"],
        json!(true)
    );
}
#[test]
fn error_echoes_mask_invisible_and_mark_truncation() {
    let mut inp = json!({"value": 1, "schema": {}});
    inp[format!("x\u{202e}{}", "y".repeat(200))] = json!(1);
    let out = direct(inp);
    let e = out["errors"][0].as_str().unwrap();
    assert!(!e.contains('\u{202e}'), "{e:?}");
    assert!(e.contains('\u{2026}'), "truncation unmarked: {e:?}");
    assert!(e.chars().count() <= 128, "{e:?}");
    let out = vv(
        json!({format!("k\u{2066}{}", "z".repeat(400)): 1}),
        json!({"type":"object","additionalProperties":false,"properties":{}}),
    );
    let e = out["errors"][0].as_str().unwrap();
    assert!(!e.contains('\u{2066}'), "{e:?}");
    assert!(e.contains('\u{2026}'), "truncation unmarked: {e:?}");
}
#[test]
fn enum_size_capped_against_quadratic_validation() {
    // Duplicate detection is hashed, but the subset validator scans
    // the enum linearly per checked value: a large items-enum times
    // an array value is quadratic work inside the node caps. (A
    // scalar against a large enum stays valid — wave89-pinned.)
    let enm: Vec<Value> = (0..20_000).map(|i| json!(i)).collect();
    let out = vv(json!(19_999), json!({"enum": enm.clone()}));
    assert_eq!(out["valid"], json!(true), "{out}");
    let arr: Vec<Value> = (0..2_000).map(|_| json!(19_999)).collect();
    let out = vv(json!(arr), json!({"type":"array","items":{"enum": enm}}));
    assert_eq!(out["valid"], json!(false), "{out}");
    assert!(
        out["errors"].to_string().contains("enum validation work"),
        "{out}"
    );
}
#[test]
fn integral_float_in_u64_range_is_integer() {
    let out =
        direct(serde_json::from_str(r#"{"value":1.0e19,"schema":{"type":"integer"}}"#).unwrap());
    assert_eq!(out["valid"], json!(true), "{out}");
    let out = direct(
        serde_json::from_str(r#"{"value":10000000000000000000,"schema":{"enum":[1.0e19]}}"#)
            .unwrap(),
    );
    assert_eq!(out["valid"], json!(true), "{out}");
}
#[test]
fn unsatisfiable_required_and_const_schemas_flagged() {
    let out = vv(
        json!({"a": 1}),
        json!({"type":"object","required":["b"],"additionalProperties":false,"properties":{"a":{}}}),
    );
    assert_eq!(out["valid"], json!(false));
    assert!(
        out["errors"].to_string().contains("unsatisfiable"),
        "required+additionalProperties contradiction not named: {out}"
    );
    let out = vv(json!("x"), json!({"type":"string","const": 7}));
    assert!(
        out["errors"].to_string().contains("unsatisfiable"),
        "const/type contradiction not named: {out}"
    );
    let out = vv(json!(5), json!({"const": 5, "minimum": 10}));
    assert!(
        out["errors"].to_string().contains("unsatisfiable"),
        "const/minimum contradiction not named: {out}"
    );
}
#[test]
fn integral_float_length_and_item_keywords_accepted() {
    let out = direct(
        serde_json::from_str(
            r#"{"value":"abc","schema":{"type":"string","minLength":2.0,"maxLength":3.0}}"#,
        )
        .unwrap(),
    );
    assert_eq!(out["valid"], json!(true), "{out}");
    let out = direct(
        serde_json::from_str(
            r#"{"value":[1],"schema":{"type":"array","minItems":1.0,"maxItems":2.0}}"#,
        )
        .unwrap(),
    );
    assert_eq!(out["valid"], json!(true), "{out}");
    // Non-integral keyword values stay refused.
    let out = direct(
        serde_json::from_str(r#"{"value":"abc","schema":{"type":"string","minLength":2.5}}"#)
            .unwrap(),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
}
