//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_string_sim::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-string-sim"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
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
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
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
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn valid() -> serde_json::Value {
    json!({"a":"MARTHA","b":"MARHTA"})
}
#[test]
fn valid_semantics_preserved_wave155() {
    let v = handle_op("similarity", &valid()).unwrap();
    assert!((v["jaro_winkler"].as_f64().unwrap() - 0.9611111111111111).abs() < 1e-12);
    let v = handle_op("similarity", &json!({"a":"","b":""})).unwrap();
    assert_eq!(v["jaro_winkler"], json!(1.0));
    // Padded/control/invisible content is data, not identity (pinned wave86/120).
    assert!(handle_op("similarity", &json!({"a":" a\u{e0100}\n","b":"a"})).is_ok());
    assert_eq!(ref_string_sim::basename("a/b/c.rs"), "c.rs");
    assert_eq!(ref_string_sim::basename("a/b/"), "");
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("similarity", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("similarity", &json!({"b":"x"})), "a", "missing");
    has(&msg("similarity", &json!({"a":null,"b":"x"})), "a", "null");
    has(&msg("similarity", &json!({"a":1,"b":"x"})), "a", "number");
    has(&msg("similarity", &json!({"a":"x"})), "b", "missing");
    has(&msg("similarity", &json!({"a":"x","b":null})), "b", "null");
    has(&msg("similarity", &json!({"a":"x","b":[]})), "b", "array");
    has(
        &msg("similarity", &json!({"a":"x","b":true})),
        "b",
        "boolean",
    );
}
#[test]
fn non_object_and_core_basename_drive_relative() {
    non_object("similarity");
    // Windows drive-relative paths: the drive prefix is not part of the
    // basename (wave120 added Windows separators; C:foo.rs came back whole).
    assert_eq!(ref_string_sim::basename("C:foo.rs"), "foo.rs");
    assert_eq!(ref_string_sim::basename("C:"), "");
    assert_eq!(ref_string_sim::basename(r"C:foo\bar.rs"), "bar.rs");
    assert_eq!(ref_string_sim::basename("ab:foo.rs"), "ab:foo.rs");
    // Overlong input names the offending field, not a bare range error.
    let big = "a".repeat(4097);
    has(&msg("similarity", &json!({"a":big,"b":"x"})), "a", "4096");
    let big = "b".repeat(4097);
    has(&msg("similarity", &json!({"a":"x","b":big})), "b", "4096");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["basename", "drive", "invisible", "missing"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "similarity",
        "{\"op\":\"similarity\",\"input\":{\"a\":\"x\",\"\\u0061\":\"y\",\"b\":\"z\"}}",
    );
}
