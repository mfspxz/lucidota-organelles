//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_jepa::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-jepa"))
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
    let o = handle_op("encoder", &json!({"x": [3, 4], "W_enc": [[1, 0], [0, 1]]})).unwrap();
    assert!((o["s"][0].as_f64().unwrap() - 0.6).abs() < 1e-12, "{o}");
    assert!((o["s"][1].as_f64().unwrap() - 0.8).abs() < 1e-12, "{o}");
    let o = handle_op(
        "energy",
        &json!({"x": [1], "y": [1], "z": [0],
        "W_enc": [[1]], "W_pred": [[1, 0]]}),
    )
    .unwrap();
    assert_eq!(o["energy"], json!(0.0));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "encoder",
        &json!({"x": [1], "W_enc": [[1]], "bogus\u{e0100}": 1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "encoder",
        &json!({"x": [1], "W_enc": [[1]], "bogus\u{3164}\u{2800}": 1}),
    );
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("encoder", &json!({"W_enc": [[1]]})), "x", "missing");
    has(
        &msg("encoder", &json!({"x": null, "W_enc": [[1]]})),
        "x",
        "null",
    );
    has(
        &msg("encoder", &json!({"x": [1, null], "W_enc": [[1, 0]]})),
        "x[1]",
        "null",
    );
    has(
        &msg("encoder", &json!({"x": [1], "W_enc": [[null]]})),
        "W_enc[0][0]",
        "null",
    );
    has(
        &msg("encoder", &json!({"x": [1], "W_enc": [[1]], "b_enc": null})),
        "b_enc",
        "null",
    );
    has(
        &msg("predictor", &json!({"s_y": [1], "z": [0]})),
        "W_pred",
        "missing",
    );
    has(
        &msg(
            "vicreg",
            &json!({"Z1": [[1], [0]], "Z2": [[1], [0]],
        "lambda_var": "x"}),
        ),
        "lambda_var",
        "string",
    );
    has(
        &msg(
            "loss_batch",
            &json!({"X": [[1]], "Y": [[1]], "Z": [[0]],
        "W_enc": [[1]]}),
        ),
        "W_pred",
        "missing",
    );
}
#[test]
fn non_object_and_core_cancelling_dot() {
    shape_named("encoder");
    // Dot 1 + 1e16 - 1e16 = 1: ascending plain sum lost the 1, so
    // the normalized direction was [0] instead of [1].
    let o = handle_op(
        "encoder",
        &json!({"x": [1, 1, 1],
        "W_enc": [[1, 1e16, -1e16]]}),
    )
    .unwrap();
    assert!((o["s"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{o}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "W_enc rows match x length",
        "b_enc length matches W_enc rows",
        "W_pred rows match s_y+z length",
        "encoder and predictor output lengths match",
        "X/Y/Z equal length",
        "Z1/Z2 share shape batch >= 2",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("encoder", "{\"x\":[1],\"W_enc\":[[1]]}");
    let (ok, _o, err) = run_bin(br#"{"op":"encoder","input":{"x":[1],"x":[2],"W_enc":[[1]]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
