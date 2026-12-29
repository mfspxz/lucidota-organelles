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
fn exact_roundtrip_and_overwrite() {
    let (h, o) = org();
    call(
        &h,
        &o,
        "put",
        json!({"key":"a","value":{"n":[1,2.5,null,true]}}),
    )
    .unwrap();
    let got = call(&h, &o, "get", json!({"key":"a"})).unwrap();
    assert_eq!(
        got,
        json!({"found":true,"key":"a","value":{"n":[1,2.5,null,true]}})
    );
    call(&h, &o, "put", json!({"key":"a","value":null})).unwrap();
    let got = call(&h, &o, "get", json!({"key":"a"})).unwrap();
    assert_eq!(got["found"], json!(true));
    assert_eq!(got["value"], Value::Null);
    let absent = call(&h, &o, "get", json!({"key":"zzz"})).unwrap();
    assert_eq!(absent, json!({"found":false,"key":"zzz"}));
    let del = call(&h, &o, "delete", json!({"key":"zzz"})).unwrap();
    assert_eq!(del["existed"], json!(false));
}

#[test]
fn missing_or_mistyped_key_value_rejected() {
    let (h, o) = org();
    for (op, input) in [
        ("put", json!({"value":1})),
        ("put", json!({"key":"a"})),
        ("put", json!({"key":1,"value":1})),
        ("put", json!({"key":"","value":1})),
        ("get", json!({})),
        ("get", json!({"key":null})),
        ("delete", json!({"key":true})),
        ("put", json!("nope")),
    ] {
        assert!(call(&h, &o, op, input.clone()).is_err(), "{op} {input}");
    }
    // Nothing was stored under the empty/default key.
    let list = call(&h, &o, "list", json!({})).unwrap();
    assert_eq!(list, json!({"keys":[],"count":0}));
}

#[test]
fn oversize_key_and_value_rejected() {
    let (h, o) = org();
    assert!(call(&h, &o, "put", json!({"key":"k".repeat(1025),"value":1})).is_err());
    assert!(call(
        &h,
        &o,
        "put",
        json!({"key":"a","value":"v".repeat(100_001)})
    )
    .is_err());
    // Deeply nested value rejected rather than recursing unbounded.
    let mut deep = json!(1);
    for _ in 0..200 {
        deep = json!([deep]);
    }
    assert!(call(&h, &o, "put", json!({"key":"deep","value":deep})).is_err());
    // Boundary key accepted.
    call(&h, &o, "put", json!({"key":"k".repeat(1024),"value":1})).unwrap();
}

#[test]
fn entry_cap_enforced_overwrite_still_allowed() {
    let (h, o) = org();
    for i in 0..10_000 {
        call(&h, &o, "put", json!({"key":format!("k{i:05}"),"value":i})).unwrap();
    }
    assert!(call(&h, &o, "put", json!({"key":"one-too-many","value":1})).is_err());
    call(&h, &o, "put", json!({"key":"k00000","value":"updated"})).unwrap();
    let list = call(&h, &o, "list", json!({})).unwrap();
    assert_eq!(list["count"], json!(10_000));
    // Deleting frees a slot.
    call(&h, &o, "delete", json!({"key":"k00001"})).unwrap();
    call(&h, &o, "put", json!({"key":"new","value":1})).unwrap();
}

#[test]
fn list_sorted_exact_unicode_keys() {
    let (h, o) = org();
    for k in ["é", "a", "Z", "aa"] {
        call(&h, &o, "put", json!({"key":k,"value":true})).unwrap();
    }
    let list = call(&h, &o, "list", json!({})).unwrap();
    assert_eq!(list["keys"], json!(["Z", "a", "aa", "é"]));
    assert_eq!(list["count"], json!(4));
}

#[test]
fn unknown_op_rejected() {
    let (h, o) = org();
    assert!(call(&h, &o, "clear", json!({})).is_err());
}
