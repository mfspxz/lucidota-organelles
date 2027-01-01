//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hdc::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hdc"))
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
    let o = handle_op("bind", &json!({"a":[1,-1],"b":[-1,-1]})).unwrap();
    assert_eq!(o["vector"], json!([-1, 1]));
    let o = handle_op("bundle", &json!({"vectors":[[1,-1],[-1,-1],[1,1]]})).unwrap();
    assert_eq!(o["vector"], json!([1, -1]));
    let o = handle_op("permute", &json!({"vector":[1,2,3]})).unwrap();
    assert_eq!(o["vector"], json!([3, 1, 2]));
    let o = handle_op("similarity", &json!({"a":[1,-1],"b":[1,1]})).unwrap();
    assert_eq!(o["similarity"], json!(0.0));
    let o = handle_op(
        "random_vector",
        &json!({"seed":18446744073709551615u64,"dim":4}),
    )
    .unwrap();
    assert_eq!(o["vector"].as_array().unwrap().len(), 4);
}
#[test]
fn extended_invisibles_identity_and_echo() {
    echo_masked("bind");
    let m = msg("symbol_vector", &json!({"symbol":"a\u{e0100}","dim":4}));
    assert!(m.contains("symbol"), "{m}");
    let m = msg("bind", &json!({"a":[1],"b":[1],"bogus\u{2800}":1}));
    assert!(!m.contains('\u{2800}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("bind", &json!({"b":[1]}));
    assert!(m.contains("a") && m.contains("missing"), "{m}");
    let m = msg("bind", &json!({"a":null,"b":[1]}));
    assert!(m.contains("a") && m.contains("null"), "{m}");
    let m = msg("bind", &json!({"a":[1,null],"b":[1,1]}));
    assert!(m.contains("a[1]") && m.contains("null"), "{m}");
    let m = msg("random_vector", &json!({"dim":4}));
    assert!(m.contains("seed") && m.contains("missing"), "{m}");
    let m = msg("random_vector", &json!({"seed":1,"dim":null}));
    assert!(m.contains("dim") && m.contains("null"), "{m}");
    let m = msg("permute", &json!({"vector":[1],"shifts":"1"}));
    assert!(m.contains("shifts") && m.contains("string"), "{m}");
    let m = msg("bundle", &json!({"vectors":[[1],[null]]}));
    assert!(m.contains("vectors[1][0]") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("bind");
    let m = msg("bundle", &json!({"vectors":["x"]}));
    assert!(m.contains("vectors[0]") && m.contains("string"), "{m}");
    let m = msg("symbol_vector", &json!({"symbol":1,"dim":4}));
    assert!(m.contains("symbol") && m.contains("number"), "{m}");
    let m = msg("random_vector", &json!({"seed":1.5,"dim":4}));
    assert!(m.contains("seed") && m.contains("number"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical identity",
        "equal length",
        "10000000 bundle work",
        "any integers, not bipolar",
        "dim defaults to 10000",
        "shifts defaults to 1",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"bind\",\"\\u006fp\":\"bind\",\"input\":{\"a\":[1],\"b\":[1]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"bind\",\"input\":{\"a\":[1],\"a\":[-1],\"b\":[1]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
