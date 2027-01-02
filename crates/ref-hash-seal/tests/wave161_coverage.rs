//! Wave161: ref-hash-seal 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_hash_seal::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_semantics_preserved_wave161() {
    let s = call("seal", json!({"data": {"b": 2, "a": [1, true, null]}})).unwrap();
    let d = s["sha256"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            "verify",
            json!({"data": {"a": [1, true, null], "b": 2}, "sha256": d})
        )
        .unwrap()["match"],
        json!(true)
    );
    // Explicit null data and invisible content are data, not identity.
    assert!(call("seal", json!({"data": null})).is_ok());
    let a = call("seal", json!({"data": "a\u{2800}"})).unwrap();
    let b = call("seal", json!({"data": "a?"})).unwrap();
    assert_ne!(a["sha256"], b["sha256"]);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        let e = call(&format!("seal{bad}{}", "x".repeat(200)), json!({"data": 1})).unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("data".into(), json!(1));
        input.insert(format!("algo{bad}{}", "y".repeat(200)), json!(true));
        let e = call("seal", Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("seal", json!({})).unwrap_err().message;
    assert!(m.contains("data") && m.contains("missing"), "{m}");
    let m = call("verify", json!({"data": 1})).unwrap_err().message;
    assert!(m.contains("sha256") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!(42), "number"),
        (json!(true), "boolean"),
        (json!([]), "array"),
        (json!({}), "object"),
    ] {
        let m = call("verify", json!({"data": 1, "sha256": v}))
            .unwrap_err()
            .message;
        assert!(m.contains("sha256") && m.contains(word), "{m} vs {word}");
    }
}
#[test]
fn non_object_and_core_digest_shapes() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = call("seal", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Uppercase / padded / short digests are malformed strings, not missing.
    for bad in [
        "A".repeat(64),
        format!(" {} ", "a".repeat(64)),
        "a".repeat(63),
    ] {
        let m = call("verify", json!({"data": 1, "sha256": bad}))
            .unwrap_err()
            .message;
        assert!(m.contains("64") && m.contains("lowercase"), "{m}");
        assert!(!m.contains("missing"), "{m}");
    }
}
#[test]
fn defect_manifest_description() {
    let m = serde_json::to_value(ref_hash_seal::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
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
    let e = call("seal", json!({"data": 1, "algorithm": "md5"})).unwrap_err();
    assert!(
        e.message.contains("algorithm") && e.message.contains("string"),
        "{:?}",
        e.message
    );
    let e = call("seal", json!({"data": 1, "extra": null})).unwrap_err();
    assert!(
        e.message.contains("extra") && e.message.contains("null"),
        "{:?}",
        e.message
    );
}
