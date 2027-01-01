//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_repo_scanner::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-repo-scanner"))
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
    let o = handle_op(
        "sliding_window",
        &json!({"text":"abcd","window":2,"step":2}),
    )
    .unwrap();
    assert_eq!(o["chunks"].as_array().unwrap().len(), 2);
    let o = handle_op("char_to_file_line", &json!({"char_pos":5,"geometry":[{"file":"a.rs","char_start":0,"char_end":10,"line_count":2}]})).unwrap();
    assert_eq!(o["file"], json!("a.rs"));
    let o = handle_op(
        "skip_filter",
        &json!({"paths":["a.rs","b.png","node_modules/c.rs"]}),
    )
    .unwrap();
    assert_eq!(o["kept"], json!(["a.rs"]));
    assert_eq!(o["skipped"], json!(2));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    echo_masked("defaults");
    let m = msg("skip_filter", &json!({"paths":["a\u{e0100}.rs"]}));
    assert!(m.contains("paths[0]"), "{m}");
    let m = msg(
        "char_to_file_line",
        &json!({"char_pos":0,"geometry":[{"file":"a\u{3164}.rs","char_start":0,"char_end":1,"line_count":1}]}),
    );
    assert!(m.contains("geometry[0].file"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("sliding_window", &json!({"window":1,"step":1})).contains("text"));
    assert!(msg("sliding_window", &json!({"window":1,"step":1})).contains("missing"));
    let m = msg("sliding_window", &json!({"text":null,"window":1,"step":1}));
    assert!(m.contains("text") && m.contains("null"), "{m}");
    let m = msg("sliding_window", &json!({"text":"x","window":"1","step":1}));
    assert!(m.contains("window") && m.contains("string"), "{m}");
    let m = msg("sliding_window", &json!({"text":"x","step":1}));
    assert!(m.contains("window") && m.contains("missing"), "{m}");
    let m = msg("char_to_file_line", &json!({"char_pos":null,"geometry":[]}));
    assert!(m.contains("char_pos") && m.contains("null"), "{m}");
    let m = msg("skip_filter", &json!({"paths":["a.rs",null]}));
    assert!(m.contains("paths[1]") && m.contains("null"), "{m}");
    let m = msg(
        "char_to_file_line",
        &json!({"char_pos":0,"geometry":[{"file":"a.rs","char_start":0,"char_end":"9","line_count":1}]}),
    );
    assert!(
        m.contains("geometry[0].char_end") && m.contains("string"),
        "{m}"
    );
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("defaults");
    let m = msg("char_to_file_line", &json!({"char_pos":0,"geometry":["x"]}));
    assert!(m.contains("geometry[0]") && m.contains("string"), "{m}");
    let m = msg(
        "char_to_file_line",
        &json!({"char_pos":0,"geometry":[{"file":"a.rs","char_start":0,"char_end":1,"line_count":1,"bogus":1}]}),
    );
    assert!(m.contains("geometry[0]") && m.contains("bogus"), "{m}");
    let m = msg("skip_filter", &json!({"paths":null}));
    assert!(m.contains("paths") && m.contains("null"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical identity",
        "sorted non-overlapping",
        "char_start < char_end",
        "10000000 total path text",
        "chunk/work cap",
        "integers within i64",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"defaults\",\"\\u006fp\":\"defaults\",\"input\":{}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"skip_filter\",\"input\":{\"paths\":[\"a.rs\"],\"paths\":[\"b.rs\"]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
