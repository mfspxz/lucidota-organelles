//! Wave137 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_thanatosis::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-thanatosis"))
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
    let o = handle_op("acceptance", &json!({"delta_e":-1,"temperature":1})).unwrap();
    assert_eq!(o["probability"], 1.0);
    let o = handle_op("cooling", &json!({"k":0})).unwrap();
    assert_eq!(o["temperature"], 1.0);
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
    let mut v = json!({"delta_e":0,"temperature":1});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("acceptance", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("acceptance", &json!({})).unwrap_err();
    let null = handle_op("acceptance", &json!({"delta_e":0,"temperature":null})).unwrap_err();
    let mistyped = handle_op("acceptance", &json!({"delta_e":"x","temperature":1})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(
        mistyped.message.contains("delta_e") && mistyped.message.contains("string"),
        "{}",
        mistyped.message
    );
    let e = handle_op("cooling", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("k"),
        "{}",
        e.message
    );
    let e = handle_op("cooling", &json!({"k":null})).unwrap_err();
    assert!(
        e.message.contains("k") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("cooling", &json!({"k":1,"alpha":null})).unwrap_err();
    assert!(
        e.message.contains("alpha") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("decide", &json!({"delta_e":0,"k":0,"seed":"x"})).unwrap_err();
    assert!(
        e.message.contains("seed") && e.message.contains("string"),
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
    assert_eq!(
        m.contracts[1].input_schema["properties"]["t0"]["default"],
        1.0
    );
    assert_eq!(
        m.contracts[1].input_schema["properties"]["alpha"]["default"],
        0.95
    );
    assert_eq!(
        m.contracts[2].input_schema["properties"]["dormancy_floor"]["default"],
        0.05
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/thanatosis.v1.json");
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
        &br#"{"op":"cooling","op":"cooling","input":{"k":0}}"#[..],
        &br#"{"op":"cooling","input":{"k":0,"k":0}}"#[..],
        &br#"{"op":"cooling","input":{"k":0,"\u006b":0}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"cooling","input":{"k":0}}"#);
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
        let e = handle_op("acceptance", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
