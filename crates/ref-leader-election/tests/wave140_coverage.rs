//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_leader_election::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-leader-election"))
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
    let o = handle_op("broadcast", &json!({"phase":3,"step":1})).unwrap();
    assert_eq!(o["p"], json!(0.25));
    let o = handle_op(
        "mis",
        &json!({"graph":{"0":[1],"1":[0]},"seed":42,"phases":0}),
    )
    .unwrap();
    assert_eq!(o["leaders"], json!([0]));
    let o = handle_op("mis", &json!({"graph":{},"seed":1})).unwrap();
    assert_eq!(o["leaders"], json!([]));
}
#[test]
fn extended_invisibles_masked_and_marked() {
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let m = msg("broadcast", &json!({"phase":1,"step":1,"z\u{e0100}":1}));
    assert!(
        !m.contains('\u{e0100}') && m.contains("unknown field"),
        "{m}"
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("broadcast", &json!({"step":1})).contains("missing"));
    let m = msg("broadcast", &json!({"phase":null,"step":1}));
    assert!(m.contains("phase") && m.contains("null"), "{m}");
    let m = msg("broadcast", &json!({"phase":"x","step":1}));
    assert!(m.contains("phase") && m.contains("string"), "{m}");
    let m = msg("mis", &json!({"graph":{},"seed":1,"phases":null}));
    assert!(m.contains("phases") && m.contains("null"), "{m}");
    let m = msg("mis", &json!({"seed":1}));
    assert!(m.contains("graph") && m.contains("missing"), "{m}");
    let m = msg("mis", &json!({"graph":{"0":[null],"1":[0]},"seed":1}));
    assert!(m.contains("[0]") && m.contains("null"), "{m}");
    let m = msg("mis", &json!({"graph":{"0":"x"},"seed":1}));
    assert!(m.contains("graph") && m.contains("string"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("broadcast");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(
        s.contains("canonical") && s.contains("symmetric") && s.contains("2^53"),
        "{s}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"broadcast\",\"\\u006fp\":\"broadcast\",\"input\":{\"phase\":1,\"step\":1}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
