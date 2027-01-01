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
fn valid_roundtrip_preserved_wave126() {
    let (h, o) = org();
    // Exact numeric identity: >2^53 integers and -0 survive storage.
    call(
        &h,
        &o,
        "put",
        json!({"key": "big", "value": 9007199254740993i64}),
    )
    .unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key": "big"})).unwrap()["value"],
        json!(9007199254740993i64)
    );
    call(&h, &o, "put", json!({"key": "negzero", "value": -0.0})).unwrap();
    let v = call(&h, &o, "get", json!({"key": "negzero"})).unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!(v == 0.0 && v.is_sign_negative(), "{v}");
    call(&h, &o, "put", json!({"key": "nullv", "value": null})).unwrap();
    let got = call(&h, &o, "get", json!({"key": "nullv"})).unwrap();
    assert_eq!(got["found"], json!(true));
    assert_eq!(got["value"], json!(null));
}

#[test]
fn manifest_read_ops_read_only_and_value_schema_described() {
    // get/list declared mutation_class null; the value schema was a
    // bare {} with none of the handler caps documented.
    let (_h, o) = org();
    let m = serde_json::to_value(o.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let want = match c["op"].as_str().unwrap() {
            "get" | "list" => "read_only",
            _ => "write",
        };
        assert_eq!(c["mutation_class"], json!(want), "{}", c["op"]);
        assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
    }
    let put = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "put")
        .unwrap()
        .clone();
    let desc = put["input_schema"]["properties"]["value"]["description"]
        .as_str()
        .unwrap_or("");
    assert!(
        desc.contains("serialized <=100000"),
        "value caps undocumented: {put}"
    );
    let key_desc = put["input_schema"]["properties"]["key"]["description"]
        .as_str()
        .unwrap_or("");
    assert!(
        key_desc.contains("canonical"),
        "key rule undocumented: {put}"
    );
}

#[test]
fn missing_vs_mistyped_and_empty_vs_oversize_distinct() {
    let (h, o) = org();
    let missing = call(&h, &o, "get", json!({})).unwrap_err();
    let mistyped = call(&h, &o, "get", json!({"key": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    let empty = call(&h, &o, "put", json!({"key": "", "value": 1})).unwrap_err();
    let oversize = call(&h, &o, "put", json!({"key": "k".repeat(1025), "value": 1})).unwrap_err();
    assert!(empty.message.contains("empty"), "{}", empty.message);
    assert!(oversize.message.contains("1024"), "{}", oversize.message);
    assert_ne!(empty.message, oversize.message);
    let missing_value = call(&h, &o, "put", json!({"key": "a"})).unwrap_err();
    assert!(
        missing_value.message.contains("missing"),
        "{}",
        missing_value.message
    );
}

#[test]
fn extended_invisible_keys_rejected_and_echo_masked() {
    // Variation selectors, tag chars, Hangul fillers, U+206A,
    // grapheme joiner, Arabic letter mark and braille blank minted
    // lookalike keys distinct from the plain key.
    let (h, o) = org();
    for k in [
        "a\u{fe0f}",
        "a\u{e0041}",
        "a\u{3164}",
        "a\u{115f}",
        "a\u{206a}",
        "a\u{34f}",
        "a\u{61c}",
        "a\u{2800}",
        "a\u{ffa0}",
        "a\u{17b4}",
    ] {
        assert!(
            call(&h, &o, "put", json!({"key": k, "value": 1})).is_err(),
            "{k:?} accepted"
        );
    }
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(0));
    let mut input = serde_json::Map::new();
    input.insert("key".into(), json!("a"));
    input.insert("value".into(), json!(1));
    input.insert(format!("evil\u{fe0f}{}", "y".repeat(5000)), json!(2));
    let e = call(&h, &o, "put", Value::Object(input)).unwrap_err();
    assert!(!e.message.contains('\u{fe0f}'), "{:?}", e.message);
    assert!(
        e.message.contains("...") || e.message.contains('…'),
        "truncation unmarked: {:?}",
        e.message
    );
}

#[test]
fn value_depth_and_size_boundaries_guard() {
    // Guard: depth cap is exact and iterative (no recursion), size
    // cap counts serialized bytes at the boundary.
    let (h, o) = org();
    let mut deep = json!(1);
    for _ in 0..64 {
        deep = json!([deep]);
    }
    assert!(
        call(&h, &o, "put", json!({"key": "deep64", "value": deep})).is_ok(),
        "64-deep value rejected"
    );
    let mut deeper = json!(1);
    for _ in 0..65 {
        deeper = json!([deeper]);
    }
    assert!(
        call(&h, &o, "put", json!({"key": "deep65", "value": deeper})).is_err(),
        "65-deep value accepted"
    );
    // Serialized string of exactly 100000 bytes: 99998 chars + quotes.
    let exact = "x".repeat(99_998);
    assert!(call(&h, &o, "put", json!({"key": "exact", "value": exact})).is_ok());
    let over = "x".repeat(99_999);
    assert!(call(&h, &o, "put", json!({"key": "over", "value": over})).is_err());
}

#[test]
fn missing_key_semantics_and_overwrite_guard() {
    let (h, o) = org();
    let got = call(&h, &o, "get", json!({"key": "nope"})).unwrap();
    assert_eq!(got["found"], json!(false));
    assert!(got.get("value").is_none(), "{got}");
    let del = call(&h, &o, "delete", json!({"key": "nope"})).unwrap();
    assert_eq!(del["existed"], json!(false));
    call(&h, &o, "put", json!({"key": "a", "value": 1})).unwrap();
    call(&h, &o, "put", json!({"key": "a", "value": 2})).unwrap();
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(1));
    assert_eq!(
        call(&h, &o, "get", json!({"key": "a"})).unwrap()["value"],
        json!(2)
    );
    // Exact key boundary in chars.
    let key = "é".repeat(1024);
    assert!(call(&h, &o, "put", json!({"key": key, "value": 3})).is_ok());
}
