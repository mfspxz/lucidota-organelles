// Wave121: ref-typed-hash 20 -> 26. Composition: 1 valid + 4 defect + 1 guard.
use organelle_host::Host;
use organelle_typed::{InvocationEnvelope, LockRegistry, TypedDispatcher};
use ref_typed_hash::{manifest_v1, seal_value, TypedHash};
use serde_json::json;
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
fn dispatcher() -> TypedDispatcher {
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    d.register_typed(TypedHash::new()).unwrap();
    d
}
fn dispatch(
    d: &TypedDispatcher,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, String> {
    d.dispatch(InvocationEnvelope::native("w121", "th", op, input))
        .map(|o| o.output)
        .map_err(|e| format!("{e}"))
}

#[test]
fn valid_semantics_preserved_wave121() {
    let d = dispatcher();
    // Unicode text: input_bytes counts bytes, not chars.
    let out = dispatch(&d, "sha256", json!({"text": "héllo"})).unwrap();
    assert_eq!(out["input_bytes"], json!(6));
    assert_eq!(out["hex"].as_str().unwrap().len(), 64);
    assert_eq!(
        dispatch(&d, "verify", json!({"text": "abc", "expected_hex": ABC})).unwrap()["matches"],
        json!(true)
    );
}

#[test]
fn defect_expected_hex_unbounded_wave121() {
    // expected_hex had no cap: cloned whole into provenance serialization.
    let d = dispatcher();
    let big = "a".repeat(4097);
    assert!(
        dispatch(&d, "verify", json!({"text": "abc", "expected_hex": big})).is_err(),
        "oversized expected_hex accepted"
    );
    let m = serde_json::to_value(manifest_v1()).unwrap();
    let v = &m["base"]["contracts"][1]["input_schema"];
    assert_eq!(
        v["properties"]["expected_hex"]["maxLength"],
        json!(4096),
        "{v}"
    );
}

#[test]
fn defect_output_schema_typed_bounds_wave121() {
    let m = serde_json::to_value(manifest_v1()).unwrap();
    let sha = &m["typed_contracts"][0]["output_schema"]["properties"];
    assert_eq!(sha["hex"]["pattern"], json!("^[0-9a-f]{64}$"), "{sha}");
    assert_eq!(sha["algorithm"]["const"], json!("sha256"), "{sha}");
    assert_eq!(sha["input_bytes"]["maximum"], json!(1000000), "{sha}");
    let ver = &m["typed_contracts"][1]["output_schema"]["properties"];
    assert_eq!(ver["hex"]["pattern"], json!("^[0-9a-f]{64}$"), "{ver}");
}

#[test]
fn defect_bidi_invisible_error_echo_wave121() {
    let d = dispatcher();
    let e = dispatch(&d, "sha256\u{202e}", json!({"text": "abc"})).unwrap_err();
    assert!(!e.contains('\u{202e}'), "raw bidi echoed: {e:?}");
}

#[test]
fn defect_seal_value_unbounded_wave121() {
    // Public seal_value hashed arbitrarily deep/large values through the
    // recursive canonicalizer with no budget.
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = json!([deep]);
    }
    assert!(seal_value(&deep).is_err(), "deep value sealed");
    let big = json!({"data": "x".repeat(1_000_001)});
    assert!(seal_value(&big).is_err(), "oversized value sealed");
    assert!(seal_value(&json!({"a": 1})).is_ok());
}

#[test]
fn guard_noncanonical_hex_still_proven_false_wave121() {
    // Pinned: non-canonical (within cap) expected_hex is a Proven false.
    let d = dispatcher();
    for bad in [ABC.to_uppercase(), format!(" {ABC}"), String::new()] {
        let out = dispatch(&d, "verify", json!({"text": "abc", "expected_hex": bad})).unwrap();
        assert_eq!(out["matches"], json!(false));
    }
}
