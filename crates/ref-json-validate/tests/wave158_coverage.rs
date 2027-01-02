//! Wave158 coverage (HOLD Jan1).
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
fn valid_semantics_preserved_wave158() {
    assert_eq!(
        vv(
            json!({"a": [1, 2]}),
            json!({"type":"object","required":["a"],"additionalProperties":false,"properties":{"a":{"type":"array","items":{"type":"integer"}}}})
        )["valid"],
        json!(true)
    );
    // Explicit null value is present and can be valid.
    assert_eq!(
        vv(json!(null), json!({"type":"null"}))["valid"],
        json!(true)
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let mut inp = json!({"value": 1, "schema": {}});
    inp[format!("x\u{e0100}\u{3164}{}", "y".repeat(200))] = json!(1);
    let out = direct(inp);
    let e = out["errors"][0].as_str().unwrap();
    assert!(!e.contains('\u{e0100}') && !e.contains('\u{3164}'), "{e:?}");
    assert!(e.contains('\u{2026}'), "no marker {e:?}");
    // Duplicate required entry echo masked too.
    let out = vv(
        json!({}),
        json!({"type":"object","required":["k\u{e0100}".to_string(), "k\u{e0100}".to_string()]}),
    );
    let s = out["errors"].to_string();
    assert!(!s.contains('\u{e0100}'), "{s:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let out = direct(json!({"schema": {}}));
    assert!(
        out["errors"].to_string().contains("missing")
            && out["errors"].to_string().contains("value"),
        "{out}"
    );
    let out = direct(json!({"value": 1}));
    assert!(
        out["errors"].to_string().contains("missing")
            && out["errors"].to_string().contains("schema"),
        "{out}"
    );
    let out = direct(json!({"value": 1, "schema": null}));
    assert!(
        out["errors"].to_string().contains("schema") && out["errors"].to_string().contains("null"),
        "{out}"
    );
    let out = direct(json!({"value": 1, "schema": "x"}));
    assert!(
        out["errors"].to_string().contains("schema")
            && out["errors"].to_string().contains("string"),
        "{out}"
    );
}
#[test]
fn non_object_and_core_contradictory_bounds() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!(1), "number"),
    ] {
        let out = direct(v);
        assert!(
            out["errors"].to_string().contains("object")
                && out["errors"].to_string().contains(word),
            "{word}: {out}"
        );
    }
    // Core: integral-float length contradiction escaped the probe.
    let out = direct(
        serde_json::from_str(
            r#"{"value":"ab","schema":{"type":"string","minLength":3.0,"maxLength":2.0}}"#,
        )
        .unwrap(),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
    assert!(out["errors"].to_string().contains("unsatisfiable"), "{out}");
    // Core: minimum/maximum beyond f64 precision compared equal.
    let out = direct(serde_json::from_str(r#"{"value":9007199254740992,"schema":{"type":"integer","minimum":9007199254740993,"maximum":9007199254740992}}"#).unwrap());
    assert_eq!(out["valid"], json!(false), "{out}");
    assert!(out["errors"].to_string().contains("unsatisfiable"), "{out}");
    // Nested contradictory bounds named too.
    let out = vv(
        json!({"a": "x"}),
        json!({"type":"object","properties":{"a":{"type":"string","minLength":3,"maxLength":2}}}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_json_validate::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "null"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_echo_masked() {
    let e = ref_json_validate::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            &format!("validate\u{e0100}{}", "y".repeat(100)),
            json!({}),
        )
        .unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
