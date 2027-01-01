//! Wave136 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_mincost_tree::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mincost-tree"))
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
    let o = handle_op("length", &json!({"a":[0,0],"b":[3,4]})).unwrap();
    assert_eq!(o["length"], 5.0);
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
    let mut v = json!({"a":[0,0],"b":[3,4]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("length", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("length", &json!({})).unwrap_err();
    let null = handle_op("length", &json!({"a":null,"b":[3,4]})).unwrap_err();
    let mistyped = handle_op("length", &json!({"a":"x","b":[3,4]})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("a"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("length", &json!({"a":[0,null],"b":[3,4]})).unwrap_err();
    assert!(
        e.message.contains("a[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "tree_cost",
        &json!({"nodes":{"r":[0,0]},"edges":[],"root":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("root") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "tree_cost",
        &json!({"nodes":{"r":[0,0]},"edges":[],"root":"r","path_weight":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("path_weight") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut nodes = serde_json::Map::new();
    nodes.insert("r\u{e0100}".to_string(), json!([0, 0]));
    assert!(
        handle_op("tree_cost", &json!({"nodes":nodes,"edges":[],"root":"r"})).is_err(),
        "extended-invisible node name accepted"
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
    let node = &m.contracts[1].input_schema["properties"]["nodes"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "node identity undeclared: {node}"
    );
    assert_eq!(
        m.contracts[1].input_schema["properties"]["path_weight"]["default"],
        0.2
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/mincost-tree.v1.json"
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
        &br#"{"op":"length","op":"length","input":{"a":[0,0],"b":[3,4]}}"#[..],
        &br#"{"op":"length","input":{"a":[0,0],"a":[0,0],"b":[3,4]}}"#[..],
        &br#"{"op":"length","input":{"a":[0,0],"\u0061":[0,0],"b":[3,4]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"length","input":{"a":[0,0],"b":[3,4]}}"#);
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
        let e = handle_op("length", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
