// Wave87: 14->20. 1 valid + 4 defect + 1 guard (non-canonical hex pinned Proven-false).
use organelle_host::Host;
use organelle_typed::{InvocationEnvelope, LockRegistry, TypedDispatcher};
use ref_typed_hash::{manifest_v1, TypedHash};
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
    d.dispatch(InvocationEnvelope::native("w87", "th", op, input))
        .map(|o| o.output)
        .map_err(|e| format!("{e:?}"))
}
#[test]
fn valid_semantics_preserved() {
    let d = dispatcher();
    assert_eq!(
        dispatch(&d, "sha256", json!({"text":"abc"})).unwrap()["hex"],
        json!(ABC)
    );
    assert_eq!(
        dispatch(&d, "verify", json!({"text":"abc","expected_hex":ABC})).unwrap()["matches"],
        json!(true)
    );
    // well-formed but wrong digest is a Proven false, not an error
    let wrong = "0".repeat(64);
    assert_eq!(
        dispatch(&d, "verify", json!({"text":"abc","expected_hex":wrong})).unwrap()["matches"],
        json!(false)
    );
    assert_eq!(
        dispatch(&d, "sha256", json!({"text":""})).unwrap()["input_bytes"],
        json!(0)
    );
}
#[test]
fn defect_manifest_schemas_closed_and_typed() {
    let m = serde_json::to_value(manifest_v1()).unwrap();
    for c in m["base"]["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{s}");
        assert_eq!(s["properties"]["text"]["maxLength"], json!(1000000), "{s}");
    }
    let v = &m["base"]["contracts"][1]["input_schema"];
    assert_eq!(
        v["properties"]["expected_hex"]["type"],
        json!("string"),
        "{v}"
    );
    for c in m["typed_contracts"].as_array().unwrap() {
        assert_eq!(
            c["output_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["output_schema"]
        );
    }
}
#[test]
fn defect_unknown_and_cross_fields_rejected() {
    let d = dispatcher();
    for (op, input) in [
        ("sha256", json!({"text":"abc","algorithm":"md5"})),
        ("sha256", json!({"text":"abc","expected_hex":ABC})),
        ("verify", json!({"text":"abc","expected_hex":ABC,"extra":1})),
        ("sha256", json!({"text":"abc","texxt":"abc"})),
    ] {
        assert!(dispatch(&d, op, input.clone()).is_err(), "{op} {input}");
    }
}
#[test]
fn guard_expected_hex_noncanonical_is_proven_false() {
    // Pinned (nim296_row34_mutation): uppercase/truncated/padded hex
    // is a deterministic mismatch, never normalized, never an error.
    let d = dispatcher();
    for bad in [
        ABC.to_uppercase(),
        format!(" {ABC}"),
        ABC[..63].to_string(),
        String::new(),
    ] {
        let out = dispatch(&d, "verify", json!({"text":"abc","expected_hex":bad})).unwrap();
        assert_eq!(out["matches"], json!(false), "{bad:?}");
    }
}
#[test]
fn defect_text_size_cap() {
    let d = dispatcher();
    let big = "a".repeat(1_000_001);
    assert!(dispatch(&d, "sha256", json!({"text":big})).is_err());
    let ok = "a".repeat(1_000_000);
    assert!(dispatch(&d, "sha256", json!({"text":ok})).is_ok());
}
#[test]
fn defect_unknown_op_echo_bounded() {
    let d = dispatcher();
    // Display (the error-message surface), not Debug struct fields.
    let e = d
        .dispatch(InvocationEnvelope::native(
            "w87",
            "th",
            "x".repeat(100_000),
            json!({"text":"abc"}),
        ))
        .unwrap_err()
        .to_string();
    assert!(e.len() < 1000, "echoed {} chars", e.len());
}
