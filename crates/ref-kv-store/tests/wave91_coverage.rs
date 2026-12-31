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
fn valid_roundtrip_preserved_wave91() {
    let (h, o) = org();
    call(&h, &o, "put", json!({"key": "a b", "value": null})).unwrap();
    call(&h, &o, "put", json!({"key": "é", "value": [1, 2]})).unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key": "a b"})).unwrap()["value"],
        json!(null)
    );
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(2));
    assert_eq!(
        call(&h, &o, "delete", json!({"key": "é"})).unwrap()["existed"],
        json!(true)
    );
}
#[test]
fn unknown_op_and_field_echoes_bounded_masked() {
    let (h, o) = org();
    let e = call(
        &h,
        &o,
        &format!("put\u{1}{}", "x".repeat(5000)),
        json!({"key": "a", "value": 1}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{1}'), "{:?}", e.message);
    let mut input = serde_json::Map::new();
    input.insert("key".into(), json!("a"));
    input.insert("value".into(), json!(1));
    input.insert(format!("evil\u{202e}{}", "y".repeat(5000)), json!(2));
    let e = call(&h, &o, "put", Value::Object(input)).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
}
#[test]
fn padded_invisible_control_keys_rejected() {
    // Lookalike keys (BOM/ZWSP/bidi padding, surrounding whitespace,
    // embedded controls) minted distinct identities from the plain key.
    let (h, o) = org();
    for k in [
        "\u{feff}a",
        "a\u{200b}",
        "\u{202e}a",
        " a",
        "a ",
        "a\nb",
        "a\u{0}b",
        "\u{ad}a",
    ] {
        assert!(
            call(&h, &o, "put", json!({"key": k, "value": 1})).is_err(),
            "{k:?}"
        );
    }
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(0));
}
#[test]
fn key_cap_counts_chars_not_bytes() {
    // Schema maxLength 1024 counts characters; handler counted bytes.
    let (h, o) = org();
    let key = "é".repeat(600); // 600 chars, 1200 bytes
    call(&h, &o, "put", json!({"key": key, "value": 7})).unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key": "é".repeat(600)})).unwrap()["value"],
        json!(7)
    );
    assert!(call(&h, &o, "put", json!({"key": "é".repeat(1025), "value": 1})).is_err());
}
#[test]
fn total_store_bytes_budgeted() {
    // 10k entries x 100KB values had no total budget (~1GB in memory).
    let (h, o) = org();
    let big = "x".repeat(99_000);
    let mut stored = 0usize;
    for i in 0..220 {
        if call(&h, &o, "put", json!({"key": format!("k{i}"), "value": big})).is_ok() {
            stored += 1;
        } else {
            break;
        }
    }
    assert!(stored < 220, "no total budget: stored {stored}");
    assert!(stored >= 100, "budget too tight: stored {stored}");
    // Prior entries intact; shrinking entries frees budget for new puts.
    assert_eq!(
        call(&h, &o, "get", json!({"key": "k0"})).unwrap()["found"],
        json!(true)
    );
    call(&h, &o, "put", json!({"key": "k0", "value": 1})).unwrap();
    call(&h, &o, "put", json!({"key": "k1", "value": 1})).unwrap();
    call(&h, &o, "put", json!({"key": "fresh", "value": big})).unwrap();
}
#[test]
fn non_object_input_rejected_as_object() {
    // list with a non-object input silently succeeded (unknown-field
    // check only ran for objects, and list needs no fields).
    let (h, o) = org();
    for (op, input) in [
        ("list", json!([])),
        ("list", json!("all")),
        ("list", json!(42)),
        ("put", json!(["a", 1])),
        ("get", json!("a")),
        ("delete", json!(null)),
    ] {
        let e = call(&h, &o, op, input.clone()).unwrap_err();
        assert!(
            e.message.contains("object"),
            "{op} {input} -> {}",
            e.message
        );
    }
}
