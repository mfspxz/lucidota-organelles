//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_runtime_caps::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-runtime-caps"))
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
fn echo_masked(op: &str) {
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
    let _ = op;
}

#[test]
fn valid_semantics_preserved_wave142() {
    assert_eq!(
        handle_op("clamp_int", &json!({"name":"n","x":5,"lo":0,"hi":10})).unwrap()["value"],
        json!(5)
    );
    assert_eq!(
        handle_op("cap_text", &json!({"s":null})).unwrap()["text"],
        json!("")
    );
    assert_eq!(
        handle_op("bounded_payload", &json!({"payload":0})).unwrap()["text"],
        json!("{}")
    );
    assert_eq!(
        handle_op("array_budget", &json!({"sizes":[3,4]})).unwrap()["total"],
        json!(7)
    );
}
#[test]
fn extended_invisibles_identity_and_echo() {
    echo_masked("constants");
    let m = msg(
        "clamp_int",
        &json!({"name":"a\u{e0100}","x":1,"lo":0,"hi":2}),
    );
    assert!(m.contains("name"), "{m}");
    let m = msg("constants", &json!({"bogus\u{3164}":1}));
    assert!(!m.contains('\u{3164}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("clamp_int", &json!({"x":1,"lo":0,"hi":2}));
    assert!(m.contains("name") && m.contains("missing"), "{m}");
    let m = msg("clamp_int", &json!({"name":"n","x":null,"lo":0,"hi":2}));
    assert!(m.contains("x") && m.contains("null"), "{m}");
    let m = msg("clamp_int", &json!({"name":"n","x":1,"lo":"0","hi":2}));
    assert!(m.contains("lo") && m.contains("string"), "{m}");
    let m = msg("cap_text", &json!({}));
    assert!(m.contains("s") && m.contains("missing"), "{m}");
    let m = msg("cap_text", &json!({"s":"x","limit":null}));
    assert!(m.contains("limit") && m.contains("null"), "{m}");
    let m = msg("array_budget", &json!({"sizes":[1,null]}));
    assert!(m.contains("sizes[1]") && m.contains("null"), "{m}");
    // u64 size above i64::MAX is a real size over budget, not mistyped.
    let m = msg("array_budget", &json!({"sizes":[18446744073709551615u64]}));
    assert!(m.contains("budget exceeded"), "{m}");
    let m = msg("bounded_payload", &json!({"max_chars":1}));
    assert!(m.contains("payload") && m.contains("missing"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("constants");
    let m = msg("array_budget", &json!({"sizes":null}));
    assert!(m.contains("sizes") && m.contains("null"), "{m}");
    let m = msg("array_budget", &json!({"sizes":[1,-2]}));
    assert!(m.contains("sizes[1]"), "{m}");
    let m = msg("cap_text", &json!({"s":1}));
    assert!(m.contains("s") && m.contains("number"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical identity",
        "string or null",
        "any JSON value",
        "depth at most 100",
        "100000 nodes",
        "falsy payload renders {}",
        "sizes are non-negative integers",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let p = &m["contracts"][3]["input_schema"]["properties"]["payload"];
    assert!(p.get("description").is_some(), "payload bare schema: {p}");
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"constants\",\"\\u006fp\":\"constants\",\"input\":{}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"cap_text\",\"input\":{\"s\":\"x\",\"s\":\"y\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
