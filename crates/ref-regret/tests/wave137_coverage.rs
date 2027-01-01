//! Wave137 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_regret::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-regret"))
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
    let o = handle_op(
        "rank",
        &json!({"actions":[{"id":"a","expected_value":1},{"id":"b","expected_value":2}]}),
    )
    .unwrap();
    assert_eq!(o["ranking"][0]["id"], "b");
    let o = handle_op(
        "strategy",
        &json!({"actions":[{"id":"a","expected_value":0},{"id":"b","expected_value":0}]}),
    )
    .unwrap();
    assert_eq!(o["weights"]["a"], 0.5);
    assert_eq!(o["n_actions"], 2);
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
    let mut v = json!({"actions":[]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("rank", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("rank", &json!({})).unwrap_err();
    let null = handle_op("rank", &json!({"actions":null})).unwrap_err();
    let mistyped = handle_op("rank", &json!({"actions":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("actions"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = handle_op(
        "rank",
        &json!({"actions":[{"id":"a","expected_value":1},{"expected_value":2}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("actions[1].id") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op(
        "rank",
        &json!({"actions":[{"id":"a","expected_value":null}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("expected_value") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "strategy",
        &json!({"actions":[{"id":"a","expected_value":1}],"counterfactuals":[{"action_id":"a","outcome_value":1,"probability":null}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("probability") && e.message.contains("null"),
        "{}",
        e.message
    );
    assert!(
        handle_op(
            "rank",
            &json!({"actions":[{"id":"a\u{e0100}","expected_value":1}]})
        )
        .is_err(),
        "extended-invisible action id accepted"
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
    let node = &m.contracts[0].input_schema["properties"]["actions"]["items"]["properties"]["cost"];
    assert_eq!(node["default"], 0.0, "cost default undeclared: {node}");
    let node = &m.contracts[0].input_schema["properties"]["counterfactuals"]["items"]["properties"]
        ["probability"];
    assert_eq!(
        node["default"], 1.0,
        "probability default undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["actions"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "actions bound undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/regret.v1.json");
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
        &br#"{"op":"rank","op":"rank","input":{"actions":[]}}"#[..],
        &br#"{"op":"rank","input":{"actions":[],"actions":[]}}"#[..],
        &br#"{"op":"rank","input":{"actions":[],"action\u0073":[]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"rank","input":{"actions":[]}}"#);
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
        let e = handle_op("rank", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
