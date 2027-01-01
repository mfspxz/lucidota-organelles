//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_label_propagation::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-label-propagation"))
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
    let o = handle_op("communities", &json!({"edges":[{"a":"x","b":"y"}]})).unwrap();
    assert_eq!(o["oscillated"], true);
    let o = handle_op(
        "score",
        &json!({"edges":[{"a":"x","b":"y"}],"communities":[["x","y"]]}),
    )
    .unwrap();
    assert!(o["modularity"].as_f64().unwrap().abs() < 1e-12);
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
    let mut v = json!({"edges":[{"a":"x","b":"y"}]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("communities", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
    // extended-invisible node minted a lookalike beside plain node
    let e = handle_op("communities", &json!({"edges":[{"a":"x\u{3164}","b":"y"}]})).unwrap_err();
    assert!(e.message.contains("edges[0].a"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("communities", &json!({})).unwrap_err();
    let null = handle_op("communities", &json!({"edges":null})).unwrap_err();
    let mistyped = handle_op("communities", &json!({"edges":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("edges"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    // element index+type
    let e = handle_op("communities", &json!({"edges":[{"b":"y"}]})).unwrap_err();
    assert!(
        e.message.contains("edges[0].a") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("communities", &json!({"edges":[{"a":null,"b":"y"}]})).unwrap_err();
    assert!(
        e.message.contains("edges[0].a") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "communities",
        &json!({"edges":[{"a":"x","b":"y","weight":"x"}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("edges[0].weight") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op(
        "communities",
        &json!({"edges":[{"a":"x","b":"y"}],"nodes":[42]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("nodes[0]") && e.message.contains("number"),
        "{}",
        e.message
    );
    // optional max_iter distinct
    let e = handle_op(
        "communities",
        &json!({"edges":[{"a":"x","b":"y"}],"max_iter":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("max_iter") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("score", &json!({"edges":[{"a":"x","b":"y"}]})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("communities"),
        "{}",
        e.message
    );
    let e = handle_op(
        "score",
        &json!({"edges":[{"a":"x","b":"y"}],"communities":[[42,"y"]]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("communities[0][0]") && e.message.contains("number"),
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
    let w = &m.contracts[0].input_schema["properties"]["edges"]["items"]["properties"]["weight"];
    assert_eq!(w["default"], 1.0, "weight default undeclared: {w}");
    assert!(
        w["description"]
            .as_str()
            .unwrap_or("")
            .contains("exclusive"),
        "weight bound undeclared: {w}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/label-propagation.v1.json"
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
        &br#"{"op":"communities","op":"communities","input":{"edges":[{"a":"x","b":"y"}]}}"#[..],
        &br#"{"op":"communities","input":{"edges":[{"a":"x","a":"x","b":"y"}]}}"#[..],
        &br#"{"op":"communities","input":{"edges":[{"a":"x","b":"y"}],"\u0065dges":[{"a":"x","b":"y"}]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"communities","input":{"edges":[{"a":"x","b":"y"}]}}"#);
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
        let e = handle_op("communities", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
