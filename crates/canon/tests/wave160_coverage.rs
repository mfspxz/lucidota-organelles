//! Wave160: canon 27 -> 33. 1 valid + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{Value, json};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    canon::organelle::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
fn decision() -> serde_json::Map<String, Value> {
    json!({"kind":"decision","id":"TEST-160","question":"q","decision":"yes",
           "alternatives":["no"],"reason":"r","evidence":["e"],"status":"active"})
    .as_object()
    .unwrap()
    .clone()
}
#[test]
fn valid_semantics_preserved_wave160() {
    assert_eq!(
        canon::bm25::tokenize("the Cat sat"),
        vec!["the", "cat", "sat"]
    );
    assert!(canon::store::validate_new("decisions", &decision()).is_ok());
    let m = canon::organelle::organelle().manifest();
    assert_eq!(m.name, "canon");
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // Invisibles split the word that renders as one token.
    assert_eq!(canon::bm25::tokenize("dig\u{2800}est"), vec!["digest"]);
    assert_eq!(canon::bm25::tokenize("dig\u{e0001}est"), vec!["digest"]);
    assert_eq!(canon::bm25::tokenize("\u{ff44}igest"), vec!["digest"]);
    // Lookalike record ids were distinct identities in the chain.
    for bad in ["TEST\u{2800}1", "TEST\u{2028}1", "TEST\u{e0001}1"] {
        let mut e = decision();
        e.insert("id".into(), json!(bad));
        assert!(
            canon::store::validate_new("decisions", &e).is_err(),
            "id {bad:?}"
        );
    }
    // Unknown-field / unknown-op echoes masked + U+2026, value shape named.
    let mut input = json!({"id":"TEST-1"});
    input[format!("admin\u{2800}{}", "x".repeat(200))] = json!(true);
    let e = call("get", input).unwrap_err();
    assert!(
        !e.message.contains('\u{2800}')
            && e.message.contains('\u{2026}')
            && e.message.contains("boolean"),
        "{:?}",
        e.message
    );
    let e = call(&format!("nope\u{2800}{}", "x".repeat(200)), json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{2800}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("get", json!({})).unwrap_err().message;
    assert!(m.contains("id") && m.contains("missing"), "{m}");
    let m = call("get", json!({"id":null})).unwrap_err().message;
    assert!(m.contains("id") && m.contains("null"), "{m}");
    let m = call("get", json!({"id":3})).unwrap_err().message;
    assert!(m.contains("id") && m.contains("number"), "{m}");
    let m = call("search", json!({"query":"x","top_n":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("top_n") && m.contains("null"), "{m}");
    let m = call("add", json!({"kind":"decisions"}))
        .unwrap_err()
        .message;
    assert!(m.contains("entry") && m.contains("missing"), "{m}");
    let m = call("add", json!({"kind":"decisions","entry":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("entry") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_top_n() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let m = call("verify", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Mistyped / out-of-range top_n silently became 10.
    for bad in [json!("10"), json!(-1), json!(0), json!(1001), json!(1.5)] {
        assert!(
            call("search", json!({"query":"x","top_n":bad.clone()})).is_err(),
            "top_n {bad}"
        );
    }
    // Unknown fields on no-arg ops were ignored.
    assert!(call("verify", json!({"admin":true})).is_err());
    assert!(call("snapshot", json!({"admin":true})).is_err());
}
#[test]
fn defect_validate_new_field_types() {
    // Required fields accepted any JSON type (number/object/bool).
    for (k, v) in [
        ("question", json!(42)),
        ("decision", json!({"x":1})),
        ("status", json!(true)),
        ("alternatives", json!("no")),
        ("evidence", json!([42])),
        ("evidence", json!([""])),
    ] {
        let mut e = decision();
        e.insert(k.into(), v.clone());
        assert!(
            canon::store::validate_new("decisions", &e).is_err(),
            "{k}={v}"
        );
    }
    // Unknown-field error names value shape, echo masked.
    let mut e = decision();
    e.insert(format!("admin\u{2800}{}", "x".repeat(200)), json!(true));
    let err = canon::store::validate_new("decisions", &e)
        .unwrap_err()
        .to_string();
    assert!(
        !err.contains('\u{2800}') && err.contains('\u{2026}') && err.contains("boolean"),
        "{err:?}"
    );
}
#[test]
fn defect_manifest_mutation_and_schemas() {
    let m = serde_json::to_value(canon::organelle::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert!(c.get("mutation_class").is_some_and(|v| !v.is_null()), "{c}");
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{c}"
        );
        assert!(
            c["description"]
                .as_str()
                .unwrap_or("")
                .contains("invisible"),
            "{c}"
        );
    }
}
