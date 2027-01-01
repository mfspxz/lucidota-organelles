//! Wave135 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_subjective_logic::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-subjective-logic"))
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
    let o=handle_op("fuse",&json!({"a":{"belief":0.6,"disbelief":0.2,"uncertainty":0.2,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}})).unwrap();
    assert!((o["fused"]["belief"].as_f64().unwrap() - 0.6).abs() < 1e-12);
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
    let mut v = json!({"a":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("fuse", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let b = json!({"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5});
    let missing = handle_op("fuse", &json!({"b":b})).unwrap_err();
    let null = handle_op("fuse", &json!({"a":null,"b":b})).unwrap_err();
    let mistyped = handle_op("fuse", &json!({"a":"x","b":b})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("a"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let missing = handle_op(
        "fuse",
        &json!({"a":{"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":b}),
    )
    .unwrap_err();
    let null = handle_op(
        "fuse",
        &json!({"a":{"belief":null,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":b}),
    )
    .unwrap_err();
    let mistyped = handle_op(
        "fuse",
        &json!({"a":{"belief":"x","disbelief":0,"uncertainty":1,"base_rate":0.5},"b":b}),
    )
    .unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("belief"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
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
    let node = &m.contracts[0].input_schema["properties"]["a"];
    assert!(
        node["description"].as_str().unwrap_or("").contains("sum"),
        "sum-to-1 undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["a"]["properties"]["belief"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("finite"),
        "finite bound undeclared: {node}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/subjective-logic.v1.json"
    );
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
        &br#"{"op":"fuse","op":"fuse","input":{"a":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}}}"#[..],
        &br#"{"op":"fuse","input":{"a":{"belief":0,"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}}}"#[..],
        &br#"{"op":"fuse","input":{"a":{"belief":0,"belie\u0066":0,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"fuse","input":{"a":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5},"b":{"belief":0,"disbelief":0,"uncertainty":1,"base_rate":0.5}}}"#);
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
        let e = handle_op("fuse", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
