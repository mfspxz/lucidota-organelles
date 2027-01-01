//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_collective_resolution::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-collective-resolution"))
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

#[test]
fn valid_semantics_preserved_wave140() {
    let o = handle_op(
        "resolve",
        &json!({"records":["a","b"],"pairs":[{"a":"a","b":"b","weight":1}]}),
    )
    .unwrap();
    assert_eq!(o["clusters"], json!([["a", "b"]]));
    assert_eq!(o["objective"], json!(1.0));
    let o = handle_op(
        "score",
        &json!({"records":["a","b"],"pairs":[],"clusters":[["a"],["b"]]}),
    )
    .unwrap();
    assert_eq!(o["is_optimal"], json!(true));
}
#[test]
fn extended_invisibles_identity_rejected() {
    let m = msg("resolve", &json!({"records":["a\u{e0100}","b"],"pairs":[]}));
    assert!(m.contains("records[0]"), "{m}");
    let m = msg("resolve", &json!({"records":["a\u{3164}","b"],"pairs":[]}));
    assert!(m.contains("records[0]"), "{m}");
    let m = msg(
        "score",
        &json!({"records":["a","b"],"pairs":[],"clusters":[["a\u{2800}"],["b"]]}),
    );
    assert!(m.contains("clusters[0][0]"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("resolve", &json!({"pairs":[]})).contains("missing"));
    let m = msg("resolve", &json!({"records":null,"pairs":[]}));
    assert!(m.contains("records") && m.contains("null"), "{m}");
    let m = msg("resolve", &json!({"records":["a",null],"pairs":[]}));
    assert!(m.contains("records[1]") && m.contains("null"), "{m}");
    let m = msg(
        "resolve",
        &json!({"records":["a","b"],"pairs":[{"a":"a","b":"b"}]}),
    );
    assert!(
        m.contains("pairs[0].weight") && m.contains("missing"),
        "{m}"
    );
    let m = msg(
        "resolve",
        &json!({"records":["a","b"],"pairs":[{"a":"a","b":"b","weight":"x"}]}),
    );
    assert!(m.contains("pairs[0].weight") && m.contains("string"), "{m}");
    let m = msg("resolve", &json!({"records":["a","b"],"pairs":["x"]}));
    assert!(m.contains("pairs[0]") && m.contains("string"), "{m}");
    let m = msg(
        "score",
        &json!({"records":["a"],"pairs":[],"clusters":[[null]]}),
    );
    assert!(m.contains("clusters[0][0]") && m.contains("null"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("resolve");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(
        s.contains("canonical")
            && s.contains("2^53")
            && s.contains("cover every record exactly once"),
        "{s}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p="{\"op\":\"resolve\",\"\\u006fp\":\"resolve\",\"input\":{\"records\":[\"a\"],\"pairs\":[]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
