//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pelt::{handle_op, manifest, total_cost};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pelt"))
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
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave146() {
    let mut y = vec![0.0; 10];
    y.extend(vec![10.0; 10]);
    let v = handle_op("pelt", &json!({"series":y,"penalty":10.0,"min_seg":2})).unwrap();
    assert_eq!(v["changepoints"], json!([10]));
    assert_eq!(v["total_cost"], json!(10.0));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("pelt", &json!({"series":[0,1],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("pelt", &json!({"series":[0,1],"bogus\u{3164}\u{2800}":1}));
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("pelt", &json!({})), "series", "missing");
    has(&msg("pelt", &json!({"series":null})), "series", "null");
    has(
        &msg("pelt", &json!({"series":[0,null]})),
        "series[1]",
        "null",
    );
    has(
        &msg("pelt", &json!({"series":[0,"x"]})),
        "series[1]",
        "string",
    );
    has(
        &msg("pelt", &json!({"series":[0,1],"penalty":null})),
        "penalty",
        "null",
    );
    has(&msg("pelt", &json!({"penalty":"x"})), "penalty", "string");
    has(
        &msg("pelt", &json!({"series":[0,1],"min_seg":null})),
        "min_seg",
        "null",
    );
    has(
        &msg("pelt", &json!({"series":[0,1],"min_seg":1.5})),
        "min_seg",
        "number",
    );
}
#[test]
fn non_object_and_core_outlier_first_cost() {
    shape_named("pelt");
    // Outlier first point defeats centring: prefix squares at 1e32 made
    // segment [1e16, 1e16+2] cost spurious ~3.6e16 instead of 2.
    let tc = total_cost(&[0.0, 1e16, 10000000000000002.0], &[1], 0.0);
    assert!((tc - 2.0).abs() < 1e-9, "{tc}");
    let v = handle_op(
        "pelt",
        &json!({"series":[0.0,1e16,10000000000000002.0],"penalty":10.0,"min_seg":1}),
    )
    .unwrap();
    assert_eq!(v["changepoints"], json!([1]), "{v}");
    assert!(
        (v["total_cost"].as_f64().unwrap() - 12.0).abs() < 1e-9,
        "{v}"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "finite series",
        "integers within 2^53",
        "BIC penalty default",
        "10000000 work cap",
        "penalty >= 0",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("pelt", "{\"series\":[0,1]}");
    let (ok, _o, err) = run_bin(br#"{"op":"pelt","input":{"series":[0,1],"series":[0,2]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
