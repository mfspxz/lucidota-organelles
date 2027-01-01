//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_physarum::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-physarum"))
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
    let o = handle_op(
        "flux",
        &json!({"conductance":2,"edge_length":4,"pressure_a":10,"pressure_b":2}),
    )
    .unwrap();
    assert_eq!(o["flux"], json!(4.0));
    let o = handle_op("update", &json!({"conductance":1,"q":2})).unwrap();
    assert!((o["conductance"].as_f64().unwrap() - 2.95).abs() < 1e-12);
    let o = handle_op(
        "step",
        &json!({"conductance":2,"edge_length":4,"pressure_a":10,"pressure_b":2}),
    )
    .unwrap();
    assert_eq!(o["flux"], json!(4.0));
}
#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let m = msg(
        "flux",
        &json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0,"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("flux", &json!({}));
    assert!(m.contains("conductance") && m.contains("missing"), "{m}");
    let m = msg(
        "flux",
        &json!({"conductance":null,"edge_length":1,"pressure_a":1,"pressure_b":0}),
    );
    assert!(m.contains("conductance") && m.contains("null"), "{m}");
    let m = msg(
        "flux",
        &json!({"conductance":"1","edge_length":1,"pressure_a":1,"pressure_b":0}),
    );
    assert!(m.contains("conductance") && m.contains("string"), "{m}");
    let m = msg(
        "flux",
        &json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0,"eps":null}),
    );
    assert!(m.contains("eps") && m.contains("null"), "{m}");
    let m = msg("update", &json!({"conductance":1,"q":true}));
    assert!(m.contains("q") && m.contains("boolean"), "{m}");
    let m = msg("update", &json!({"conductance":1,"q":1,"dt":null}));
    assert!(m.contains("dt") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("flux");
    let m = msg(
        "step",
        &json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0,"gain":"x"}),
    );
    assert!(m.contains("gain") && m.contains("string"), "{m}");
    let m = msg(
        "flux",
        &json!({"conductance":9007199254740993u64,"edge_length":1,"pressure_a":1,"pressure_b":0}),
    );
    assert!(m.contains("conductance"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "edge_length > 0 exclusive",
        "eps > 0 exclusive",
        "integers within 2^53",
        "dt default 1",
        "decay default 0.05",
        "conductance >= 0",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "flux",
        "{\"conductance\":1,\"edge_length\":1,\"pressure_a\":1,\"pressure_b\":0}",
    );
    let (ok, _o, err) = run_bin(br#"{"op":"flux","input":{"conductance":1,"conductance":2,"edge_length":1,"pressure_a":1,"pressure_b":0}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
