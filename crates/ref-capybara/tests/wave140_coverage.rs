//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_capybara::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-capybara"))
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
    let o = handle_op("clamp", &json!({"x":[-1,0.5,2],"lower":0,"upper":1})).unwrap();
    assert_eq!(o["x"], json!([0.0, 0.5, 1.0]));
    let o = handle_op("social", &json!({"x":[0],"g_best":[2],"r1":0.5,"k":1})).unwrap();
    assert_eq!(o["x"], json!([1.0]));
    let o = handle_op("evasion_delta", &json!({"t":0,"t_max":10})).unwrap();
    assert_eq!(o["delta"], json!(1.0));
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
    let m = msg(
        "clamp",
        &json!({"x":[1],"lower":0,"upper":1,"z\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(
        msg("clamp", &json!({})).contains("missing"),
        "{}",
        msg("clamp", &json!({}))
    );
    let m = msg("clamp", &json!({"x":[1],"lower":null,"upper":1}));
    assert!(m.contains("lower") && m.contains("null"), "{m}");
    let m = msg("clamp", &json!({"x":[1],"lower":"a","upper":1}));
    assert!(m.contains("lower") && m.contains("string"), "{m}");
    let m = msg("clamp", &json!({"x":[1,null],"lower":0,"upper":1}));
    assert!(m.contains("x[1]") && m.contains("null"), "{m}");
    let m = msg("social", &json!({"x":[1],"g_best":[1],"k":null,"r1":0.5}));
    assert!(m.contains("k") && m.contains("null"), "{m}");
    let m = msg("evasion_delta", &json!({"t_max":10}));
    assert!(m.contains("t") && m.contains("missing"), "{m}");
    let m = msg("predator", &json!({"x":[1],"delta":1,"r2":"a"}));
    assert!(m.contains("r2") && m.contains("string"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("clamp");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(s.contains("2^53") && s.contains("equal"), "{s}");
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p =
        "{\"op\":\"clamp\",\"\\u006fp\":\"clamp\",\"input\":{\"x\":[1],\"lower\":0,\"upper\":1}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
