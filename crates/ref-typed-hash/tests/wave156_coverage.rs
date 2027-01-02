//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use organelle_typed::{
    EnvironmentCapsule, InvocationEnvelope, LockRegistry, TypedDispatcher, TypedOrganelle,
};
use ref_typed_hash::{manifest_v1, seal_value, HashInput, TypedHash};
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
    d.dispatch(InvocationEnvelope::native("w156", "th", op, input))
        .map(|o| o.output)
        .map_err(|e| format!("{e}"))
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave156() {
    let d = dispatcher();
    let out = dispatch(&d, "sha256", json!({"text": "abc"})).unwrap();
    assert_eq!(out["hex"], json!(ABC));
    assert_eq!(out["input_bytes"], json!(3));
    // Text content is data: padded/control/invisible content hashes as-is.
    assert!(dispatch(&d, "sha256", json!({"text": " a\u{e0100}\n"})).is_ok());
    assert_eq!(
        dispatch(&d, "verify", json!({"text": "abc", "expected_hex": ABC})).unwrap()["matches"],
        json!(true)
    );
    // Non-canonical expected_hex stays a Proven false (pinned).
    assert_eq!(
        dispatch(
            &d,
            "verify",
            json!({"text": "abc", "expected_hex": ABC.to_uppercase()})
        )
        .unwrap()["matches"],
        json!(false)
    );
    assert!(seal_value(&json!({"a": [1, 2, 3]})).is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    // Direct trait surface: the host surface check echoes unknown ops
    // before the organelle is reached (host layer, out of scope here).
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let capsule = EnvironmentCapsule::from_context(&CallContext::new("w156", vec![]));
    let host = Host::new();
    let e = TypedHash::new()
        .handle_typed(
            &capsule,
            &*host,
            &bad,
            HashInput {
                text: "abc".into(),
                expected_hex: None,
            },
        )
        .unwrap_err()
        .to_string();
    assert!(
        !e.contains('\u{e0100}') && !e.contains('\u{3164}') && !e.contains('\u{2800}'),
        "leaked {e:?}"
    );
    assert!(e.contains('\u{2026}'), "no truncation marker {e}");
    assert!(e.contains("unknown op"), "{e}");
}

#[test]
fn missing_null_mistyped_distinct() {
    let d = dispatcher();
    // Host schema layer names the missing field.
    has(
        &dispatch(&d, "sha256", json!({})).unwrap_err(),
        "text",
        "missing",
    );
    // Typed decode distinguishes null from mistyped by actual shape.
    let e = serde_json::from_value::<HashInput>(json!({"text": null}))
        .unwrap_err()
        .to_string();
    has(&e, "null", "string");
    let e = serde_json::from_value::<HashInput>(json!({"text": 1}))
        .unwrap_err()
        .to_string();
    has(&e, "integer", "string");
    // Cross-field rules name the field and the missing/extra state.
    has(
        &dispatch(&d, "verify", json!({"text": "abc"})).unwrap_err(),
        "expected_hex",
        "missing",
    );
    has(
        &dispatch(&d, "sha256", json!({"text": "abc", "expected_hex": ABC})).unwrap_err(),
        "expected_hex",
        "not accepted",
    );
}

#[test]
fn non_object_and_core_number_budget() {
    // Non-object typed input names the actual shape at decode.
    for (v, word) in [
        (json!([]), "length"),
        (json!(null), "null"),
        (json!("x"), "string"),
    ] {
        let e = serde_json::from_value::<HashInput>(v)
            .unwrap_err()
            .to_string();
        assert!(e.contains(word), "{word}: {e}");
    }
    // Core defect: the seal_value budget counted 8 bytes per node, but a
    // canonical i64::MIN is 20 bytes — 60k of them canonicalize to
    // ~1.26M bytes, over the 1,000,000 canonical-byte cap, yet sealed.
    let big: Vec<i64> = vec![i64::MIN; 60_000];
    let e = seal_value(&json!(big)).unwrap_err();
    has(&e, "1000000", "canonical");
    assert!(seal_value(&json!(vec![i64::MIN; 100])).is_ok());
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest_v1()).unwrap();
    for c in m["base"]["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "canonical"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}

#[test]
fn manifest_json_synced_and_duplicate_keys_rejected() {
    // No CLI surface exists for this typed organelle (dispatcher is the
    // surface; inventing a CLI would bypass it) — duplicate keys are
    // rejected at typed decode, and the checked-in manifest JSON must
    // carry the same strictness declarations as code.
    let e = serde_json::from_str::<HashInput>(r#"{"text":"a","text":"b"}"#)
        .unwrap_err()
        .to_string();
    assert!(e.contains("duplicate"), "{e}");
    let from_file: serde_json::Value =
        serde_json::from_str(include_str!("../manifests/typed-hash.v1.json")).unwrap();
    for c in from_file["base"]["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    assert!(
        from_file["base"]["description"]
            .as_str()
            .unwrap()
            .contains("invisible"),
        "{from_file}"
    );
}
