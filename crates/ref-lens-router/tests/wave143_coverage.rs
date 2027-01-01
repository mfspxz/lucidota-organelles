//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_lens_router::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lens-router"))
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
fn shape_named(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked() {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

#[test]
fn valid_semantics_preserved_wave143() {
    let inp = json!({"raw_command":"go","normalized_intent":"go","context":{"a":1}});
    let o = handle_op("confidence", &inp).unwrap();
    assert_eq!(o["confidence_bps"], json!(8300));
    let o = handle_op(
        "route_stub",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"db_check":{"x":1}}),
    )
    .unwrap();
    assert_eq!(o["db_check"], json!({"x":1}));
    let o = handle_op("ternary_vector", &inp).unwrap();
    assert_eq!(o["ternary_vector"].as_array().unwrap().len(), 12);
}
#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let m = msg(
        "confidence",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("confidence", &json!({}));
    assert!(m.contains("raw_command") && m.contains("missing"), "{m}");
    let m = msg(
        "confidence",
        &json!({"raw_command":null,"normalized_intent":"go","context":{}}),
    );
    assert!(m.contains("raw_command") && m.contains("null"), "{m}");
    let m = msg(
        "confidence",
        &json!({"raw_command":1,"normalized_intent":"go","context":{}}),
    );
    assert!(m.contains("raw_command") && m.contains("number"), "{m}");
    let m = msg(
        "confidence",
        &json!({"raw_command":"go","normalized_intent":"go"}),
    );
    assert!(m.contains("context") && m.contains("missing"), "{m}");
    let m = msg(
        "confidence",
        &json!({"raw_command":"go","normalized_intent":"go","context":null}),
    );
    assert!(m.contains("context") && m.contains("null"), "{m}");
    let m = msg(
        "confidence",
        &json!({"raw_command":"go","normalized_intent":"go","context":[]}),
    );
    assert!(m.contains("context") && m.contains("array"), "{m}");
    let m = msg(
        "ternary_vector",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"dims":null}),
    );
    assert!(m.contains("dims") && m.contains("null"), "{m}");
    let m = msg(
        "route_stub",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"dry_run":"x"}),
    );
    assert!(m.contains("dry_run") && m.contains("string"), "{m}");
}
#[test]
fn non_object_and_created_at_invisible() {
    shape_named("confidence");
    let m = msg(
        "route_stub",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"created_at":"2026\u{e0100}"}),
    );
    assert!(m.contains("created_at"), "{m}");
    let m = msg(
        "route_stub",
        &json!({"raw_command":"go","normalized_intent":"go","context":{},"created_at":null}),
    );
    assert!(m.contains("created_at") && m.contains("null"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "no NUL",
        "depth at most 100",
        "100000 nodes",
        "1000000 total chars",
        "db_check any JSON value or null",
        "no control or invisible",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "confidence",
        "{\"raw_command\":\"go\",\"normalized_intent\":\"go\",\"context\":{}}",
    );
    let (ok, _o, err) = run_bin(br#"{"op":"confidence","input":{"raw_command":"go","normalized_intent":"go","context":{"a":1,"a":2}}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
