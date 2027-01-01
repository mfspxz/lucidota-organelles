//! Wave132 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_auc::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-auc"))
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
fn valid_semantics_preserved_wave132() {
    let o = handle_op("auc", &json!({"pos": [0.9, 0.8], "neg": [0.1, 0.7]})).unwrap();
    assert_eq!(o["auc"], json!(1.0));
    assert_eq!(
        handle_op("auc", &json!({"pos": [1.0], "neg": [1.0]})).unwrap()["auc"],
        json!(0.5)
    );
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
    // Variation-selector supplement / Hangul filler / braille blank
    // leaked through error echoes; truncation had no marker.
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
    let mut v = json!({"pos": [1.0], "neg": [0.0]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("auc", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = handle_op("auc", &json!({"neg": [0.0]})).unwrap_err();
    let null = handle_op("auc", &json!({"pos": null, "neg": [0.0]})).unwrap_err();
    let mistyped = handle_op("auc", &json!({"pos": "x", "neg": [0.0]})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("pos"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("auc", &json!({"pos": [null], "neg": [0.0]})).unwrap_err();
    assert!(
        e.message.contains("pos[0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("auc", &json!({"pos": [1.0], "neg": [0.0, "x"]})).unwrap_err();
    assert!(
        e.message.contains("neg[1]") && e.message.contains("string"),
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
    let pos = &m.contracts[0].input_schema["properties"]["pos"];
    assert!(
        pos["description"].as_str().unwrap_or("").contains("2^53"),
        "exact-integer bound undeclared: {pos}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/auc.v1.json");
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
        &br#"{"op":"auc","op":"auc","input":{"pos":[1],"neg":[0]}}"#[..],
        &br#"{"op":"auc","input":{"pos":[1],"pos":[0],"neg":[0]}}"#[..],
        &br#"{"op":"auc","input":{"pos":[1],"neg":[0],"n\u0065g":[1]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"auc","input":{"pos":[1],"neg":[0]}}"#);
    assert!(ok, "{out}");
}

#[test]
fn non_object_input_shape_named() {
    // Non-object inputs were all "object required": the actual shape
    // (array/null/string/number/boolean) was masked.
    for (v, shape) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(42), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("auc", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
