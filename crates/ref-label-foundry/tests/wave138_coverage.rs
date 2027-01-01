//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_label_foundry::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-label-foundry"))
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
    let o = handle_op("aggregate", &json!({"batches":[[{"doc_id":"a","label":1},{"doc_id":"a","label":0},{"doc_id":"b","label":-1}]]})).unwrap();
    assert_eq!(o["labels"][0]["doc_id"], "a");
    assert_eq!(o["labels"][0]["label"], 1);
    let o = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"}],"given":[0],"probs":[0.9]}),
    )
    .unwrap();
    assert_eq!(o["errors"][0]["doc_id"], "a");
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
    let mut v = json!({"batches":[]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("aggregate", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
    // extended-invisible doc_id minted a lookalike beside plain id
    let e = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a\u{e0100}","label":1}]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("doc_id"), "{}", e.message);
    // unknown record field was silently dropped (typo dropping)
    let e = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a","label":1,"labe1":0}]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("unknown"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("aggregate", &json!({})).unwrap_err();
    let null = handle_op("aggregate", &json!({"batches":null})).unwrap_err();
    let mistyped = handle_op("aggregate", &json!({"batches":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("batches"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    // element index+type: batch, record, label, doc_id
    let e = handle_op("aggregate", &json!({"batches":[42]})).unwrap_err();
    assert!(
        e.message.contains("batches[0]") && e.message.contains("number"),
        "{}",
        e.message
    );
    let e = handle_op("aggregate", &json!({"batches":[[{"label":1}]]})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("doc_id"),
        "{}",
        e.message
    );
    let e = handle_op("aggregate", &json!({"batches":[[{"doc_id":"a"}]]})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("label"),
        "{}",
        e.message
    );
    let e = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":null,"label":1}]]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("doc_id") && e.message.contains("null"),
        "{}",
        e.message
    );
    // optional threshold distinct; given/probs element index
    let e = handle_op(
        "errors",
        &json!({"docs":[],"given":[],"probs":[],"threshold":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("threshold") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"}],"given":["x"],"probs":[0.5]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("given[0]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"}],"given":[0],"probs":[null]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("probs[0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("errors", &json!({"given":[],"probs":[]})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("docs"),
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
        m.contracts[1].input_schema["properties"]["threshold"]["default"],
        0.65
    );
    let rec = &m.contracts[0].input_schema["properties"]["batches"]["items"]["items"];
    assert_eq!(rec["additionalProperties"], false, "record open: {rec}");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/label-foundry.v1.json"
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
        &br#"{"op":"aggregate","op":"aggregate","input":{"batches":[]}}"#[..],
        &br#"{"op":"aggregate","input":{"batches":[],"batches":[]}}"#[..],
        &br#"{"op":"aggregate","input":{"batches":[[{"doc_id":"a","doc_id":"a","label":1}]]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"aggregate","input":{"batches":[]}}"#);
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
        let e = handle_op("aggregate", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
