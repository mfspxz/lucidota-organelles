//! Wave161: ref-kv-store 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn org() -> (Arc<Host>, Arc<dyn organelle_host::Organelle>) {
    (Host::new(), ref_kv_store::organelle())
}
fn call(
    h: &Host,
    o: &Arc<dyn organelle_host::Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    o.handle(
        &CallContext::new("t", vec!["kv.write".into()]),
        h,
        op,
        input,
    )
}
#[test]
fn valid_semantics_preserved_wave161() {
    let (h, o) = org();
    // Explicit null value and invisible content are values, not identity.
    call(&h, &o, "put", json!({"key":"n","value":null})).unwrap();
    let got = call(&h, &o, "get", json!({"key":"n"})).unwrap();
    assert_eq!(got["found"], json!(true));
    assert_eq!(got["value"], json!(null));
    call(&h, &o, "put", json!({"key":"héllo","value":"a\u{2800}"})).unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key":"héllo"})).unwrap()["value"],
        json!("a\u{2800}")
    );
    assert_eq!(
        call(&h, &o, "list", json!({})).unwrap()["keys"],
        json!(["héllo", "n"])
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let (h, o) = org();
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        // Lookalike keys carrying extended invisibles were minted.
        let key = format!("a{bad}b");
        assert!(
            call(&h, &o, "put", json!({"key":key,"value":1})).is_err(),
            "{bad:?} key accepted"
        );
        assert!(call(&h, &o, "get", json!({"key":key})).is_err());
        let e = call(
            &h,
            &o,
            &format!("get{bad}{}", "x".repeat(200)),
            json!({"key":"a"}),
        )
        .unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("key".into(), json!("a"));
        input.insert(format!("ttl{bad}{}", "y".repeat(200)), json!(true));
        let e = call(&h, &o, "get", Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
    }
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(0));
}
#[test]
fn missing_null_mistyped_distinct() {
    let (h, o) = org();
    let m = call(&h, &o, "get", json!({})).unwrap_err().message;
    assert!(m.contains("key") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!(42), "number"),
        (json!(true), "boolean"),
        (json!([]), "array"),
    ] {
        let m = call(&h, &o, "get", json!({"key": v})).unwrap_err().message;
        assert!(m.contains("key") && m.contains(word), "{m} vs {word}");
    }
    let m = call(&h, &o, "put", json!({"key":"a"})).unwrap_err().message;
    assert!(m.contains("value") && m.contains("missing"), "{m}");
    // Empty vs oversize key stay distinct.
    let m = call(&h, &o, "get", json!({"key":""})).unwrap_err().message;
    assert!(m.contains("empty"), "{m}");
    let m = call(&h, &o, "get", json!({"key":"x".repeat(1025)}))
        .unwrap_err()
        .message;
    assert!(m.contains("1024"), "{m}");
}
#[test]
fn non_object_and_core_key_shapes() {
    let (h, o) = org();
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = call(&h, &o, "list", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Padded keys refused; interior-space keys are distinct identities.
    assert!(call(&h, &o, "put", json!({"key":" a","value":1})).is_err());
    call(&h, &o, "put", json!({"key":"a b","value":1})).unwrap();
    call(&h, &o, "put", json!({"key":"a b","value":2})).unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key":"a b"})).unwrap()["value"],
        json!(2)
    );
    assert_eq!(
        call(&h, &o, "delete", json!({"key":"missing"})).unwrap()["existed"],
        json!(false)
    );
}
#[test]
fn defect_manifest_description() {
    let m = serde_json::to_value(ref_kv_store::organelle().manifest()).unwrap();
    let classes: Vec<Value> = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["mutation_class"].clone())
        .collect();
    assert_eq!(
        classes,
        vec![
            json!("write"),
            json!("read_only"),
            json!("write"),
            json!("read_only")
        ]
    );
    for c in m["contracts"].as_array().unwrap() {
        assert!(
            c["description"]
                .as_str()
                .unwrap_or("")
                .contains("invisible"),
            "{c}"
        );
    }
    assert!(
        m["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{m}"
    );
}
#[test]
fn defect_unknown_field_value_shape() {
    let (h, o) = org();
    let e = call(&h, &o, "get", json!({"key":"a","default":1})).unwrap_err();
    assert!(
        e.message.contains("default") && e.message.contains("number"),
        "{:?}",
        e.message
    );
    let e = call(&h, &o, "put", json!({"key":"a","value":1,"ttl":null})).unwrap_err();
    assert!(
        e.message.contains("ttl") && e.message.contains("null"),
        "{:?}",
        e.message
    );
}
