//! Wave133 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_domain_pack::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-domain-pack"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn valid_semantics_preserved_wave133() {
    let o = handle_op("payload", &json!({"prompt":"hi"})).unwrap();
    assert_eq!(o["max_tokens"], 2500);
    assert_eq!(o["messages"][0]["content"], "hi");
    let o = handle_op(
        "strip_fences",
        &json!({"content":"```rust\nfn main() {}\n```"}),
    )
    .unwrap();
    assert_eq!(o["code"], "fn main() {}");
    let o = handle_op("workorders", &json!({})).unwrap();
    assert_eq!(o["workorders"].as_array().unwrap().len(), 9);
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let mut v = json!({"prompt":"hi"});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("payload", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );

    // Invisible-only prompt/content passed the non-blank checks.
    assert!(handle_op("payload", &json!({"prompt":"\u{e0100}\u{3164}"})).is_err());
    assert!(handle_op("strip_fences", &json!({"content":"\u{e0100}\u{2800}"})).is_err());
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("payload", &json!({})).unwrap_err();
    let null = handle_op("payload", &json!({"prompt":null})).unwrap_err();
    let mistyped = handle_op("payload", &json!({"prompt":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("prompt"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = handle_op("payload", &json!({"prompt":"hi","max_tokens":null})).unwrap_err();
    assert!(
        e.message.contains("max_tokens") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("strip_fences", &json!({"content":true})).unwrap_err();
    assert!(
        e.message.contains("content") && e.message.contains("boolean"),
        "{}",
        e.message
    );
}

#[test]
fn manifest_mutation_class_schema_and_file_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let node = &m.contracts[1].input_schema["properties"]["prompt"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("non-blank"),
        "handler bound undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/domain-pack.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"payload","op":"payload","input":{"prompt":"hi"}}"#[..],
        &br#"{"op":"payload","input":{"prompt":"hi","prompt":"yo"}}"#[..],
        &br#"{"op":"payload","input":{"prompt":"hi","prom\u0070t":"yo"}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"payload","input":{"prompt":"hi"}}"#);
    assert!(ok, "{out}");
}

#[test]
fn non_object_input_shape_named() {
    for (v, shape) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(42), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("payload", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
