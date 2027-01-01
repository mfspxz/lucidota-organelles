//! Wave135 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_graph_diff::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-graph-diff"))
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
fn valid_semantics_preserved_wave135() {
    let o = handle_op(
        "diff",
        &json!({"old":{"p":{"a":["h1"]}},"new":{"p":{"a":["h1"]}}}),
    )
    .unwrap();
    assert_eq!(o["identical"], json!(true));
    assert_eq!(o["exit_code"], json!(0));
    let o = handle_op("exit_code", &json!({"identical":false})).unwrap();
    assert_eq!(o["exit_code"], json!(2));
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
    let mut v = json!({"old":{},"new":{}});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("diff", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("diff", &json!({"new":{}})).unwrap_err();
    let null = handle_op("diff", &json!({"old":null,"new":{}})).unwrap_err();
    let mistyped = handle_op("diff", &json!({"old":"x","new":{}})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("old"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("exit_code", &json!({"identical":null})).unwrap_err();
    assert!(
        e.message.contains("identical") && e.message.contains("null"),
        "{}",
        e.message
    );
    // extended-invisible canonical names must not mint lookalikes
    assert!(
        handle_op("diff", &json!({"old":{"p\u{e0100}":{}},"new":{}})).is_err(),
        "extended-invisible partition accepted"
    );
    assert!(
        handle_op("diff", &json!({"old":{"p":{"a\u{3164}":[]}},"new":{}})).is_err(),
        "extended-invisible id accepted"
    );
    assert!(
        handle_op("diff", &json!({"old":{"p":{"a":["h\u{2800}"]}},"new":{}})).is_err(),
        "extended-invisible attr accepted"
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
    let node = &m.contracts[0].input_schema["properties"]["old"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "canonical bound undeclared: {node}"
    );
    let node = &m.contracts[1].input_schema["properties"]["identical"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("exit_code"),
        "exit_code mapping undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/graph-diff.v1.json");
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
        &br#"{"op":"diff","op":"diff","input":{"old":{},"new":{}}}"#[..],
        &br#"{"op":"diff","input":{"old":{},"old":{},"new":{}}}"#[..],
        &br#"{"op":"diff","input":{"old":{},"ol\u0064":{},"new":{}}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"diff","input":{"old":{},"new":{}}}"#);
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
        let e = handle_op("diff", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
