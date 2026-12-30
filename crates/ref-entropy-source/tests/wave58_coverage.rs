use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_entropy_source::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_fill_preserved() {
    let out = call("fill", json!({"len": 32})).unwrap();
    assert_eq!(out["len"], json!(32));
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 64);
    let zero = call("fill", json!({"len": 0})).unwrap();
    assert_eq!(zero["bytes_hex"], json!(""));
}
#[test]
fn unknown_seed_field_rejected() {
    // seed was silently ignored; caller could believe output was seeded.
    assert!(call("fill", json!({"len": 16, "seed": 42})).is_err());
}
#[test]
fn unknown_typo_field_rejected() {
    assert!(call("fill", json!({"len": 16, "lenn": 32})).is_err());
    assert!(call("fill", json!({"len": 16, "deterministic": true})).is_err());
}
#[test]
fn manifest_schema_closed() {
    let m = ref_entropy_source::organelle().manifest();
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}
#[test]
fn integral_float_len_accepted() {
    // JSON Schema integer accepts 32.0 at the host gate; direct handle rejected it.
    let out = call("fill", json!({"len": 32.0})).unwrap();
    assert_eq!(out["len"], json!(32));
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 64);
}
#[test]
fn integral_float_boundaries() {
    assert_eq!(call("fill", json!({"len": 0.0})).unwrap()["len"], json!(0));
    assert!(call("fill", json!({"len": 65537.0})).is_err());
    assert!(call("fill", json!({"len": 1.5})).is_err());
    assert!(call("fill", json!({"len": -1.0})).is_err());
}
