//! Wave136 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_simrank::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-simrank"))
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
    let o = handle_op("similarity", &json!({"edges":[{"from":"prof","to":"alice"},{"from":"prof","to":"bob"}],"pairs":[{"a":"alice","b":"bob"}]})).unwrap();
    assert!((o["pairs"][0]["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-9);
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
    let mut v = json!({"edges":[{"from":"a","to":"b"}]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("similarity", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("similarity", &json!({})).unwrap_err();
    let null = handle_op("similarity", &json!({"edges":null})).unwrap_err();
    let mistyped = handle_op("similarity", &json!({"edges":"x"})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("edges"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op(
        "similarity",
        &json!({"edges":[{"from":"a","to":"b"}],"decay":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("decay") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("similarity", &json!({"edges":[{"to":"b"}]})).unwrap_err();
    assert!(
        e.message.contains("edges[0]") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("topk", &json!({"edges":[{"from":"a","to":"b"}],"node":"a"})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("k"),
        "{}",
        e.message
    );
    assert!(
        handle_op(
            "similarity",
            &json!({"edges":[{"from":"a\u{e0100}","to":"b"}]})
        )
        .is_err(),
        "extended-invisible node accepted"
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
    let node = &m.contracts[0].input_schema["properties"]["decay"];
    assert!(
        node["description"].as_str().unwrap_or("").contains("(0,1)"),
        "decay bound undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["edges"];
    assert!(
        node["description"].as_str().unwrap_or("").contains("256"),
        "node cap undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/simrank.v1.json");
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
        &br#"{"op":"similarity","op":"similarity","input":{"edges":[{"from":"a","to":"b"}]}}"#[..],
        &br#"{"op":"similarity","input":{"edges":[{"from":"a","from":"a","to":"b"}]}}"#[..],
        &br#"{"op":"similarity","input":{"edges":[{"from":"a","fro\u006d":"a","to":"b"}]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) =
        run_bin(br#"{"op":"similarity","input":{"edges":[{"from":"a","to":"b"}]}}"#);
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
        let e = handle_op("similarity", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
