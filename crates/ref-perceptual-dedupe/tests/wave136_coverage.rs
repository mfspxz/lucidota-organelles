//! Wave136 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_perceptual_dedupe::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-perceptual-dedupe"))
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
fn valid_semantics_preserved_wave136() {
    let o = handle_op("dhash", &json!({"values":[3,1,2]})).unwrap();
    assert_eq!(o["hash"], "2");
    assert_eq!(o["bits"], 2);
    let o = handle_op("hamming", &json!({"a":5,"b":3})).unwrap();
    assert_eq!(o["hamming"], 2);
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
    let mut v = json!({"values":[2,1]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("dhash", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("dhash", &json!({})).unwrap_err();
    let null = handle_op("dhash", &json!({"values":null})).unwrap_err();
    let mistyped = handle_op("dhash", &json!({"values":"x"})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("values"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("dhash", &json!({"values":[1,null]})).unwrap_err();
    assert!(
        e.message.contains("values[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("hamming", &json!({"a":1})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("b"),
        "{}",
        e.message
    );
    let e = handle_op("cluster", &json!({"hashes":{"x":1},"max_distance":null})).unwrap_err();
    assert!(
        e.message.contains("max_distance") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("cluster", &json!({"hashes":{"x":"y"}})).unwrap_err();
    assert!(
        e.message.contains("hashes") && e.message.contains("string"),
        "{}",
        e.message
    );
    assert!(
        handle_op("cluster", &json!({"hashes":{"x\u{e0100}":1}})).is_err(),
        "extended-invisible hash name accepted"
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
    let node = &m.contracts[0].input_schema["properties"]["values"];
    assert!(
        node["description"].as_str().unwrap_or("").contains("2^53"),
        "exact-integer bound undeclared: {node}"
    );
    let node = &m.contracts[3].input_schema["properties"]["hashes"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "hash names undeclared: {node}"
    );
    assert_eq!(
        m.contracts[3].input_schema["properties"]["max_distance"]["default"],
        4
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/perceptual-dedupe.v1.json"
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
        &br#"{"op":"dhash","op":"dhash","input":{"values":[2,1]}}"#[..],
        &br#"{"op":"dhash","input":{"values":[2,1],"values":[2,1]}}"#[..],
        &br#"{"op":"dhash","input":{"values":[2,1],"value\u0073":[2,1]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"dhash","input":{"values":[2,1]}}"#);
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
        let e = handle_op("dhash", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
