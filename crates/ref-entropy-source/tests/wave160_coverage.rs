//! Wave160: ref-entropy-source 28 -> 34. 1 valid + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_entropy_source::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_semantics_preserved_wave160() {
    let out = call("fill", json!({"len":16})).unwrap();
    assert_eq!(out["len"], json!(16));
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 32);
    assert_eq!(
        call("fill", json!({"len":0})).unwrap()["bytes_hex"],
        json!("")
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // U+17b4/U+2028/U+206a/U+E0100 echoes leaked whole.
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        let e = call(&format!("fill{bad}{}", "x".repeat(200)), json!({"len":1})).unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("len".into(), json!(1));
        input.insert(format!("seed{bad}{}", "y".repeat(200)), json!(true));
        let e = call("fill", Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
    }
    // EntropyError Display/Debug mask the extended set too.
    let e = ref_entropy_source::EntropyError("boom\u{2800}\u{2028}".into());
    assert!(!e.to_string().contains('\u{2800}'), "{e}");
    assert!(!format!("{e:?}").contains('\u{2028}'), "{e:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("fill", json!({})).unwrap_err().message;
    assert!(m.contains("len") && m.contains("missing"), "{m}");
    let m = call("fill", json!({"len":null})).unwrap_err().message;
    assert!(m.contains("len") && m.contains("null"), "{m}");
    let m = call("fill", json!({"len":"16"})).unwrap_err().message;
    assert!(m.contains("len") && m.contains("string"), "{m}");
    let m = call("fill", json!({"len":true})).unwrap_err().message;
    assert!(m.contains("len") && m.contains("boolean"), "{m}");
    let m = call("fill", json!({"len":[]})).unwrap_err().message;
    assert!(m.contains("len") && m.contains("array"), "{m}");
}
#[test]
fn non_object_and_core_len_shapes() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let m = call("fill", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Negative / fractional / oversize float classes stay distinct.
    let m = call("fill", json!({"len":-1})).unwrap_err().message;
    assert!(m.contains("0..="), "{m}");
    let m = call("fill", json!({"len":1.5})).unwrap_err().message;
    assert!(m.contains("integer"), "{m}");
    let m = call("fill", json!({"len":65537})).unwrap_err().message;
    assert!(m.contains("exceeds"), "{m}");
}
#[test]
fn defect_manifest_description() {
    let m = serde_json::to_value(ref_entropy_source::organelle().manifest()).unwrap();
    let c = &m["contracts"][0];
    assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    assert!(
        c["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{c}"
    );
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
    let e = call("fill", json!({"len":1,"seed":42})).unwrap_err();
    assert!(
        e.message.contains("seed") && e.message.contains("number"),
        "{:?}",
        e.message
    );
    let e = call("fill", json!({"len":1,"seed":null})).unwrap_err();
    assert!(
        e.message.contains("seed") && e.message.contains("null"),
        "{:?}",
        e.message
    );
}
