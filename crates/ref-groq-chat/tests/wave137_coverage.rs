//! Wave137 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_chat::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-chat"))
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
        "build_messages",
        &json!({"system":"be terse","prompt":"hello"}),
    )
    .unwrap();
    assert_eq!(o["messages"].as_array().unwrap().len(), 2);
    assert_eq!(o["messages"][1]["role"], "user");
    let o = handle_op(
        "payload",
        &json!({"model":"llama-3.1-8b-instant","messages":[{"role":"user","content":"hi"}]}),
    )
    .unwrap();
    assert_eq!(o["base_url"], "https://api.groq.com/openai/v1");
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
    let mut v = json!({"system":"","prompt":"hi"});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("build_messages", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("build_messages", &json!({})).unwrap_err();
    let null = handle_op("build_messages", &json!({"system":null,"prompt":"hi"})).unwrap_err();
    let mistyped = handle_op("build_messages", &json!({"system":"","prompt":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("system"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(
        mistyped.message.contains("prompt") && mistyped.message.contains("number"),
        "{}",
        mistyped.message
    );
    let e = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":"hi"},{"content":"x"}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("messages[1].role") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":null}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("messages[0].content") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":"hi"}],"log_prompts":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("log_prompts") && e.message.contains("null"),
        "{}",
        e.message
    );
    assert!(
        handle_op(
            "message_receipts",
            &json!({"messages":[{"role":"user\u{e0100}","content":"hi"}]})
        )
        .is_err(),
        "extended-invisible role accepted"
    );
    assert!(
        handle_op(
            "payload",
            &json!({"model":"m\u{3164}","messages":[{"role":"user","content":"hi"}]})
        )
        .is_err(),
        "extended-invisible model accepted"
    );
    assert!(
        handle_op(
            "build_messages",
            &json!({"system":"","prompt":"\u{e0100}\u{3164}"})
        )
        .is_err(),
        "invisible-only prompt accepted as non-blank"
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
    let node = &m.contracts[0].input_schema["properties"]["prompt"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("non-blank"),
        "prompt bound undeclared: {node}"
    );
    assert_eq!(
        m.contracts[1].input_schema["properties"]["log_prompts"]["default"],
        false
    );
    let node = &m.contracts[1].input_schema["properties"]["messages"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("10000000"),
        "messages bound undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/groq-chat.v1.json");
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
        &br#"{"op":"build_messages","op":"build_messages","input":{"system":"","prompt":"hi"}}"#[..],
        &br#"{"op":"build_messages","input":{"system":"","prompt":"hi","prompt":"hi"}}"#[..],
        &br#"{"op":"build_messages","input":{"system":"","prompt":"hi","promp\u0074":"hi"}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"build_messages","input":{"system":"","prompt":"hi"}}"#);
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
        let e = handle_op("build_messages", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
