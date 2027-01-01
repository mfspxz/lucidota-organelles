//! Wave133 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_trigram_search::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-trigram-search"))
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
fn valid_semantics_preserved_wave133() {
    let o = handle_op(
        "search",
        &json!({"documents":[
        {"id":"a","text":"Capability gap detection"},
        {"id":"b","text":"periodicity detection organelle"}],"query":"etection"}),
    )
    .unwrap();
    assert_eq!(o["method"], "trigram-index");
    assert_eq!(o["matched_docs"], 2);
    let o = handle_op("trigrams", &json!({"text":"Abab"})).unwrap();
    assert_eq!(o["trigrams"], json!(["aba", "bab"]));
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
    let mut v = json!({"documents":[{"id":"a","text":"hello world"}],"query":"hello"});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("search", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );

    // Extended invisibles in a document id minted lookalike identities.
    let e = handle_op(
        "search",
        &json!({"documents":[
        {"id":"a\u{e0100}","text":"hello world"}],"query":"hello"}),
    )
    .unwrap_err();
    assert!(e.message.contains("unique"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"hi there"}]}),
    )
    .unwrap_err();
    let null = handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"hi there"}],"query":null}),
    )
    .unwrap_err();
    let mistyped = handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"hi there"}],"query":42}),
    )
    .unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("query"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = handle_op(
        "search",
        &json!({"documents":[{"id":7,"text":"hi there"}],"query":"hi"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("documents[0].id") && e.message.contains("number"),
        "{}",
        e.message
    );
    let e = handle_op("search", &json!({"documents":[null],"query":"hi"})).unwrap_err();
    assert!(
        e.message.contains("documents[0]") && e.message.contains("null"),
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
    let node = &m.contracts[0].input_schema["properties"]["documents"]["items"]["properties"]["id"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "handler bound undeclared: {node}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/trigram-search.v1.json"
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
        &br#"{"op":"trigrams","op":"trigrams","input":{"text":"abcd"}}"#[..],
        &br#"{"op":"trigrams","input":{"text":"abcd","text":"wxyz"}}"#[..],
        &br#"{"op":"trigrams","input":{"text":"abcd","te\u0078t":"wxyz"}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"trigrams","input":{"text":"abcd"}}"#);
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
        let e = handle_op("search", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
