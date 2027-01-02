//! Wave161: ref-file-cas 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-fc-w161-{tag}-{}", std::process::id()));
    let dir = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    let h = Host::new();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    (h, dir)
}
fn call(
    h: &Host,
    dir: &str,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    ref_file_cas::organelle_with_dir(dir.to_string()).handle(
        &CallContext::new("t", vec!["cas.write".into()]),
        h,
        op,
        input,
    )
}
#[test]
fn valid_semantics_preserved_wave161() {
    let (h, dir) = setup("valid");
    // Invisible/newline content and empty content are content.
    let put = call(&h, &dir, "put", json!({"content":"a\u{2800}\nb"})).unwrap();
    let got = call(&h, &dir, "get", json!({"id": put["id"]})).unwrap();
    assert_eq!(got["content"], json!("a\u{2800}\nb"));
    let empty = call(&h, &dir, "put", json!({"content":""})).unwrap();
    assert_eq!(empty["bytes"], json!(0));
    assert_eq!(
        call(&h, &dir, "get", json!({"id": empty["id"]})).unwrap()["content"],
        json!("")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let (h, dir) = setup("invisible");
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        let e = call(
            &h,
            &dir,
            &format!("put{bad}{}", "x".repeat(200)),
            json!({"content":"x"}),
        )
        .unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("content".into(), json!("x"));
        input.insert(format!("name{bad}{}", "y".repeat(200)), json!(true));
        let e = call(&h, &dir, "put", Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
        // Invisible-carrying id is malformed, never echoed, never a miss.
        let id = format!("{}{bad}", "a".repeat(63));
        let e = call(&h, &dir, "get", json!({"id": id})).unwrap_err();
        assert!(!e.message.contains(bad), "{bad:?} {:?}", e.message);
        assert!(e.message.contains("malformed"), "{:?}", e.message);
    }
    assert!(!std::path::Path::new(&dir).exists());
}
#[test]
fn missing_null_mistyped_distinct() {
    let (h, dir) = setup("fields");
    let m = call(&h, &dir, "put", json!({})).unwrap_err().message;
    assert!(m.contains("content") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!(42), "number"),
        (json!(true), "boolean"),
        (json!([]), "array"),
    ] {
        let m = call(&h, &dir, "put", json!({"content": v}))
            .unwrap_err()
            .message;
        assert!(m.contains("content") && m.contains(word), "{m} vs {word}");
    }
    let m = call(&h, &dir, "get", json!({})).unwrap_err().message;
    assert!(m.contains("id") && m.contains("missing"), "{m}");
    let m = call(&h, &dir, "get", json!({"id": null}))
        .unwrap_err()
        .message;
    assert!(m.contains("id") && m.contains("null"), "{m}");
    assert!(!std::path::Path::new(&dir).exists());
}
#[test]
fn non_object_and_core_id_content() {
    let (h, dir) = setup("nonobject");
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = call(&h, &dir, "put", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Uppercase/padded id malformed; well-formed absent id is a miss.
    for bad_id in ["A".repeat(64), format!(" {} ", "a".repeat(64))] {
        let m = call(&h, &dir, "get", json!({"id": bad_id}))
            .unwrap_err()
            .message;
        assert!(m.contains("malformed"), "{m}");
    }
    assert_eq!(
        call(&h, &dir, "get", json!({"id": "0".repeat(64)})).unwrap()["found"],
        json!(false)
    );
    // Oversize content refused before touching disk.
    let m = call(&h, &dir, "put", json!({"content": "x".repeat(1_000_001)}))
        .unwrap_err()
        .message;
    assert!(m.contains("1000000"), "{m}");
    assert!(!std::path::Path::new(&dir).exists());
}
#[test]
fn defect_manifest_description() {
    let (h, dir) = setup("manifest");
    let _ = h;
    let m = serde_json::to_value(ref_file_cas::organelle_with_dir(dir).manifest()).unwrap();
    assert_eq!(m["contracts"][0]["mutation_class"], json!("write"));
    assert_eq!(m["contracts"][1]["mutation_class"], json!("read_only"));
    for c in m["contracts"].as_array().unwrap() {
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
    let (h, dir) = setup("unknown");
    let e = call(&h, &dir, "put", json!({"content":"x","name":"y"})).unwrap_err();
    assert!(
        e.message.contains("name") && e.message.contains("string"),
        "{:?}",
        e.message
    );
    let e = call(
        &h,
        &dir,
        "get",
        json!({"id": "0".repeat(64), "verify": true}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("verify") && e.message.contains("boolean"),
        "{:?}",
        e.message
    );
}
