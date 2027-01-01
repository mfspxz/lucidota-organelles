//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_path_signature::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-path-signature"))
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
    let o = handle_op("signature", &json!({"path":[[0,0],[1,0]],"depth":1})).unwrap();
    assert_eq!(o["signature_level1"], json!([1.0, 0.0]));
    let o = handle_op("lead_lag", &json!({"path":[[0,0],[1,2]]})).unwrap();
    assert_eq!(o["path"][0], json!([0.0, 0.0, 0.0, 0.0]));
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
    let mut v = json!({"path":[[0,0],[1,0]]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("signature", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("signature", &json!({})).unwrap_err();
    let null = handle_op("signature", &json!({"path":null})).unwrap_err();
    let mistyped = handle_op("signature", &json!({"path":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("path"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    // element index+type path[i][j]
    let e = handle_op("signature", &json!({"path":[[0,0],[1,"x"]]})).unwrap_err();
    assert!(
        e.message.contains("path[1][1]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("signature", &json!({"path":[[0,null]]})).unwrap_err();
    assert!(
        e.message.contains("path[0][1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("signature", &json!({"path":[42]})).unwrap_err();
    assert!(
        e.message.contains("path[0]") && e.message.contains("number"),
        "{}",
        e.message
    );
    // optional depth distinct
    let e = handle_op("signature", &json!({"path":[[0]],"depth":null})).unwrap_err();
    assert!(
        e.message.contains("depth") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("signature", &json!({"path":[[0]],"depth":"x"})).unwrap_err();
    assert!(
        e.message.contains("depth") && e.message.contains("string"),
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
    for c in &m.contracts {
        let p = &c.input_schema["properties"]["path"];
        assert!(
            p["description"].as_str().unwrap_or("").contains("100000"),
            "path bound undeclared {}: {p}",
            c.op
        );
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/path-signature.v1.json"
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
        &br#"{"op":"signature","op":"signature","input":{"path":[[0]]}}"#[..],
        &br#"{"op":"signature","input":{"path":[[0]],"path":[[0]]}}"#[..],
        &br#"{"op":"signature","input":{"path":[[0]],"\u0070ath":[[0]]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"signature","input":{"path":[[0]]}}"#);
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
        let e = handle_op("signature", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
