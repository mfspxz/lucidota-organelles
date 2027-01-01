//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hoeffding::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hoeffding"))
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
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave145() {
    let o = handle_op("bound", &json!({"r": 0.5, "n": 100})).unwrap();
    assert!(
        (o["epsilon"].as_f64().unwrap() - 0.14194231068887775).abs() < 1e-12,
        "{o}"
    );
    let o = handle_op("gini_impurity", &json!({"labels": [0, 1]})).unwrap();
    assert_eq!(o["gini_impurity"], json!(0.5));
    let o = handle_op(
        "gini_gain",
        &json!({"parent": [0, 1], "left": [0], "right": [1]}),
    )
    .unwrap();
    assert_eq!(o["gini_gain"], json!(0.5));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("bound", &json!({"r": 0.5, "n": 10, "bogus\u{e0100}": 1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "streaming",
        &json!({"examples": [
        {"label": 0, "features": {"f\u{e0100}": 1}},
        {"label": 1, "features": {"f\u{e0100}": 0}}]})
    )
    .is_err());
    assert!(handle_op(
        "streaming",
        &json!({"examples": [
        {"label": 0, "features": {"f\u{3164}": 1}},
        {"label": 1, "features": {"f\u{3164}": 0}}]})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bound", &json!({"n": 10})), "r", "missing");
    has(&msg("bound", &json!({"r": null, "n": 10})), "r", "null");
    has(&msg("bound", &json!({"r": 0.5})), "n", "missing");
    has(&msg("bound", &json!({"r": 0.5, "n": null})), "n", "null");
    has(
        &msg("bound", &json!({"r": 0.5, "n": 10, "delta": "x"})),
        "delta",
        "string",
    );
    has(
        &msg("gini_coefficient", &json!({"values": [1, null]})),
        "values[1]",
        "null",
    );
    has(
        &msg("gini_impurity", &json!({"labels": [0, "x"]})),
        "labels[1]",
        "string",
    );
    has(
        &msg("streaming", &json!({"examples": [{"features": {}}]})),
        "examples[0].label",
        "missing",
    );
    has(
        &msg("streaming", &json!({"examples": [{"label": null}]})),
        "examples[0].label",
        "null",
    );
    has(
        &msg(
            "streaming",
            &json!({"examples": [{"label": 0, "features": null}]}),
        ),
        "examples[0].features",
        "null",
    );
    has(
        &msg(
            "streaming",
            &json!({"examples": [
        {"label": 0, "features": {"f": null}}]}),
        ),
        "features.f",
        "null",
    );
}
#[test]
fn non_object_and_core_insufficient_epsilon() {
    shape_named("bound");
    // One example reported epsilon=0 although the bound is positive
    // (same defect wave112 fixed for empty hybrid).
    let o = handle_op(
        "streaming",
        &json!({"examples": [{"label": 0, "features": {"f": 1}}]}),
    )
    .unwrap();
    assert_eq!(o["reason"], json!("insufficient_examples"));
    assert!(
        (o["epsilon"].as_f64().unwrap() - 1.4194231068887775).abs() < 1e-12,
        "{o}"
    );
    // Labels beyond 2^53 silently rounded for JSON consumers.
    assert!(handle_op("gini_impurity", &json!({"labels": [9007199254740993u64]})).is_err());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "r > 0 exclusive",
        "delta in (0,1) exclusive",
        "left and right partition parent",
        "canonical feature identity",
        "same feature set",
        "labels within 2^53",
        "integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("bound", "{\"r\":0.5,\"n\":10}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"streaming","input":{"examples":[{"label":0,"features":{"f":1,"f":0}}]}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
