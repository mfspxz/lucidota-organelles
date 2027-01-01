//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_caputo::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-caputo"))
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
    let o = handle_op("gamma", &json!({"z": 5})).unwrap();
    assert!((o["gamma"].as_f64().unwrap() - 24.0).abs() < 1e-9, "{o}");
    let o = handle_op("decay", &json!({"t": [1.0], "alpha": 2})).unwrap();
    assert!((o["decay"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{o}");
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [], "x": [2], "alpha": 1,
        "A": [[1]], "B": [[3]], "C": [[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([6.0]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("gamma", &json!({"z": 2, "bogus\u{e0100}": 1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("gamma", &json!({"z": 2, "bogus\u{3164}\u{2800}": 1}));
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("gamma", &json!({})), "z", "missing");
    has(&msg("gamma", &json!({"z": null})), "z", "null");
    has(&msg("gamma", &json!({"z": "2"})), "z", "string");
    has(&msg("decay", &json!({"alpha": 1})), "t", "missing");
    has(&msg("decay", &json!({"t": null, "alpha": 1})), "t", "null");
    has(
        &msg("decay", &json!({"t": [1, null], "alpha": 1})),
        "t[1]",
        "null",
    );
    has(
        &msg("decay", &json!({"t": [1], "alpha": 1, "scale": null})),
        "scale",
        "null",
    );
    has(
        &msg(
            "derivative",
            &json!({"f": [0, "x"], "t": [0, 1], "alpha": 0.5}),
        ),
        "f[1]",
        "string",
    );
    has(
        &msg(
            "ssm_step",
            &json!({"h_history": [[null]], "x": [1], "alpha": 1,
        "A": [[1]], "B": [[1]], "C": [[1]]}),
        ),
        "h_history[0][0]",
        "null",
    );
    has(
        &msg(
            "ssm_step",
            &json!({"h_history": [], "x": [1], "alpha": 1,
        "A": [[1]], "B": [[1]], "C": [[1]], "dt": "x"}),
        ),
        "dt",
        "string",
    );
}
#[test]
fn non_object_and_core_cancelling_product_sum() {
    shape_named("gamma");
    // 1 + 1e16 - 1e16 = 1: plain exponent-space sum lost the 1.
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [], "x": [1, 1, 1],
        "alpha": 1, "A": [[1]], "B": [[1, 1e16, -1e16]], "C": [[1]]}),
    )
    .unwrap();
    assert!((o["h_new"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{o}");
    assert!((o["y_new"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{o}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "gamma pole at non-positive integers",
        "alpha in (0,1) exclusive",
        "strictly increasing t",
        "alpha > 0 exclusive",
        "dt > 0 exclusive",
        "shapes match B dimension",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("gamma", "{\"z\":2}");
    let (ok, _o, err) = run_bin(br#"{"op":"decay","input":{"t":[1],"t":[2],"alpha":1}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
