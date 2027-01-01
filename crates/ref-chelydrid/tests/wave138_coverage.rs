//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_chelydrid::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-chelydrid"))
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
    let o = handle_op("pulse", &json!({"peak_force":10,"steps":3})).unwrap();
    assert_eq!(o["force_series"], json!([0.0, 10.0, 0.0]));
    let o = handle_op(
        "integrate",
        &json!({"force_series":[10,10],"dt":0.1,"m_head":1}),
    )
    .unwrap();
    assert!(o["velocity"].as_f64().unwrap() > 0.0);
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
    let mut v = json!({"peak_force":1,"steps":1});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("pulse", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("pulse", &json!({"steps":1})).unwrap_err();
    let null = handle_op("pulse", &json!({"peak_force":null,"steps":1})).unwrap_err();
    let mistyped = handle_op("pulse", &json!({"peak_force":"x","steps":1})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("peak_force"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    // optional distinct
    let e = handle_op(
        "integrate",
        &json!({"force_series":[],"dt":0.1,"m_head":1,"drag_cd":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("drag_cd") && e.message.contains("null"),
        "{}",
        e.message
    );
    // steps missing/null/mistyped distinct
    let e = handle_op("pulse", &json!({"peak_force":1})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("steps"),
        "{}",
        e.message
    );
    let e = handle_op("pulse", &json!({"peak_force":1,"steps":null})).unwrap_err();
    assert!(
        e.message.contains("steps") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "burst",
        &json!({"work_value":1,"cost_drag":0,"urgency_force":1,"steps":"x"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("steps") && e.message.contains("string"),
        "{}",
        e.message
    );
    // force_series element index+type, and missing/null/mistyped array
    let e = handle_op("integrate", &json!({"dt":0.1,"m_head":1})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("force_series"),
        "{}",
        e.message
    );
    let e = handle_op(
        "integrate",
        &json!({"force_series":[1,"x"],"dt":0.1,"m_head":1}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("force_series[1]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op(
        "integrate",
        &json!({"force_series":[1,null],"dt":0.1,"m_head":1}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("force_series[1]") && e.message.contains("null"),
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
    let dt = &m.contracts[0].input_schema["properties"]["dt"];
    assert!(
        dt["description"]
            .as_str()
            .unwrap_or("")
            .contains("exclusive"),
        "dt bound undeclared: {dt}"
    );
    let fs = &m.contracts[0].input_schema["properties"]["force_series"];
    assert!(
        fs["description"].as_str().unwrap_or("").contains("2^53"),
        "force bound undeclared: {fs}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/chelydrid.v1.json");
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
        &br#"{"op":"pulse","op":"pulse","input":{"peak_force":1,"steps":1}}"#[..],
        &br#"{"op":"pulse","input":{"peak_force":1,"peak_force":1,"steps":1}}"#[..],
        &br#"{"op":"pulse","input":{"peak_force":1,"steps":1,"\u0073teps":1}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"pulse","input":{"peak_force":1,"steps":1}}"#);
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
        let e = handle_op("pulse", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
