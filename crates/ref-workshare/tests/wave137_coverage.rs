//! Wave137 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_workshare::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-workshare"))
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
fn valid_semantics_preserved_wave137() {
    let o = handle_op("allocate", &json!({"total_units":100})).unwrap();
    assert_eq!(o["deterministic_units"], 90.0);
    assert_eq!(o["llm_units"], 10.0);
    assert_eq!(o["lanes"].as_array().unwrap().len(), 4);
    let o = handle_op("savings", &json!({"total_units":100})).unwrap();
    assert_eq!(o["token_savings_pct"], 90.0);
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
    let mut v = json!({"total_units":100});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("allocate", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("allocate", &json!({})).unwrap_err();
    let null = handle_op("allocate", &json!({"total_units":null})).unwrap_err();
    let mistyped = handle_op("allocate", &json!({"total_units":"x"})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("total_units"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op(
        "allocate",
        &json!({"total_units":100,"deterministic_target_pct":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("deterministic_target_pct") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("allocate", &json!({"total_units":100,"groups":["a",null]})).unwrap_err();
    assert!(
        e.message.contains("groups[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("allocate", &json!({"total_units":100,"groups":null})).unwrap_err();
    assert!(
        e.message.contains("groups") && e.message.contains("null"),
        "{}",
        e.message
    );
    assert!(
        handle_op(
            "allocate",
            &json!({"total_units":100,"groups":["a\u{e0100}"]})
        )
        .is_err(),
        "extended-invisible group accepted"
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
    assert_eq!(
        m.contracts[0].input_schema["properties"]["deterministic_target_pct"]["default"],
        90.0
    );
    let node = &m.contracts[0].input_schema["properties"]["total_units"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("positive"),
        "total_units bound undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["groups"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "groups bound undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/workshare.v1.json");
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
        &br#"{"op":"allocate","op":"allocate","input":{"total_units":100}}"#[..],
        &br#"{"op":"allocate","input":{"total_units":100,"total_units":100}}"#[..],
        &br#"{"op":"allocate","input":{"total_units":100,"total_unit\u0073":100}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"allocate","input":{"total_units":100}}"#);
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
        let e = handle_op("allocate", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
