use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_entropy_source::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_fill_preserved_wave91() {
    let out = call("fill", json!({"len": 16})).unwrap();
    assert_eq!(out["len"], json!(16));
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 32);
    assert_eq!(
        call("fill", json!({"len": 0})).unwrap()["bytes_hex"],
        json!("")
    );
}
#[test]
fn unknown_op_and_field_echoes_bounded_masked() {
    let e = call(&format!("fill\u{1}{}", "x".repeat(5000)), json!({"len": 1})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{1}'), "{:?}", e.message);
    let mut input = serde_json::Map::new();
    input.insert("len".into(), json!(1));
    input.insert(format!("evil\u{202e}{}", "y".repeat(5000)), json!(2));
    let e = call("fill", Value::Object(input)).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
}
#[test]
fn non_object_input_rejected_as_object() {
    for input in [
        json!([32]),
        json!("len"),
        json!(32),
        json!(null),
        json!(true),
    ] {
        let e = call("fill", input.clone()).unwrap_err();
        assert!(e.message.contains("object"), "{input} -> {}", e.message);
    }
}
#[test]
fn len_error_classes_are_distinct() {
    // Missing, mistyped, negative/fractional and oversize len all
    // collapsed into "len must be an integer" (oversize integral
    // floats included), masking which contract was violated.
    let e = call("fill", json!({})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    // Wave160: null is its own class, not "integer".
    let e = call("fill", json!({"len": null})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    for input in [json!({"len": "32"}), json!({"len": true})] {
        let e = call("fill", input.clone()).unwrap_err();
        assert!(e.message.contains("integer"), "{input} -> {}", e.message);
    }
    for input in [json!({"len": -1}), json!({"len": 1.5})] {
        let e = call("fill", input.clone()).unwrap_err();
        assert!(e.message.contains("0..="), "{input} -> {}", e.message);
    }
    let e = call("fill", json!({"len": 65537.0})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
#[test]
fn entropy_error_display_bounded_masked() {
    // EntropyError's pub field let any caller mint an unbounded,
    // control-laden error string that Display echoed whole.
    let e = ref_entropy_source::EntropyError(format!("boom\u{1}{}", "x".repeat(5000)));
    let s = e.to_string();
    assert!(s.len() < 200, "{}", s.len());
    assert!(!s.contains('\u{1}'), "{s:?}");
}
#[test]
fn max_boundary_and_direct_fill_guard() {
    // Guard: exact max boundary and direct API shape, before and after.
    let out = call("fill", json!({"len": 65536})).unwrap();
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 131072);
    let mut buf = [0u8; 32];
    ref_entropy_source::fill_bytes(&mut buf).unwrap();
    assert!(buf.iter().any(|b| *b != 0));
    ref_entropy_source::fill_bytes(&mut []).unwrap();
    assert!(!ref_entropy_source::source_name().is_empty());
}
