//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_korpus_text::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-korpus-text"))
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
fn valid_semantics_preserved_wave138() {
    let o = handle_op("entropy", &json!({"text":"ab"})).unwrap();
    assert_eq!(o["entropy"], 1.0);
    let o = handle_op("vector_literal", &json!({"values":[32767]})).unwrap();
    assert_eq!(o["vector_literal"], "[1.00000000]");
    let o = handle_op("minhash", &json!({"text":"a b c d e","k":2})).unwrap();
    assert_eq!(o["shingle_count"], 1);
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
    let mut v = json!({"text":"ab"});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("entropy", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
    // invisible inside a word changed the shingle hash (lookalike text)
    let plain = handle_op(
        "minhash",
        &json!({"text":"alpha beta gamma delta epsilon","k":4}),
    )
    .unwrap();
    let look = handle_op(
        "minhash",
        &json!({"text":"alp\u{e0100}ha beta gamma delta epsilon","k":4}),
    )
    .unwrap();
    assert_eq!(plain["signature"], look["signature"]);
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("entropy", &json!({})).unwrap_err();
    let null = handle_op("entropy", &json!({"text":null})).unwrap_err();
    let mistyped = handle_op("entropy", &json!({"text":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("text"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    // optional k / int16_max distinct
    let e = handle_op("minhash", &json!({"text":"a","k":null})).unwrap_err();
    assert!(
        e.message.contains("k must") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("vector_literal", &json!({"values":[1],"int16_max":null})).unwrap_err();
    assert!(
        e.message.contains("int16_max") && e.message.contains("null"),
        "{}",
        e.message
    );
    // values missing/null/mistyped + element index
    let e = handle_op("vector_literal", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("values"),
        "{}",
        e.message
    );
    let e = handle_op("vector_literal", &json!({"values":null})).unwrap_err();
    assert!(
        e.message.contains("values") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("vector_literal", &json!({"values":[1,"x"]})).unwrap_err();
    assert!(
        e.message.contains("values[1]") && e.message.contains("string"),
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
    let mx = &m.contracts[2].input_schema["properties"]["int16_max"];
    assert!(
        mx["description"]
            .as_str()
            .unwrap_or("")
            .contains("exclusive"),
        "int16_max bound undeclared: {mx}"
    );
    let vals = &m.contracts[2].input_schema["properties"]["values"];
    assert!(
        vals["description"].as_str().unwrap_or("").contains("2^53"),
        "values bound undeclared: {vals}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/korpus-text.v1.json");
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
        &br#"{"op":"entropy","op":"entropy","input":{"text":"ab"}}"#[..],
        &br#"{"op":"entropy","input":{"text":"ab","text":"ab"}}"#[..],
        &br#"{"op":"entropy","input":{"text":"ab","\u0074ext":"ab"}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"entropy","input":{"text":"ab"}}"#);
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
        let e = handle_op("entropy", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
