//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_fractional_hdc::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-fractional-hdc"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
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
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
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
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn valid() -> serde_json::Value {
    json!({"X":[[1,0],[0,0]],"Y":[[1,0],[0,0]]})
}
#[test]
fn valid_semantics_preserved_wave151() {
    assert_eq!(
        handle_op("similarity", &valid()).unwrap()["similarity"],
        json!(1.0)
    );
    let v = handle_op("bundle", &json!({"hvs":[[[1,0]],[[0,1]]]})).unwrap();
    assert_eq!(v["result"].as_array().unwrap().len(), 1);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("bind", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bind", &json!({})), "X", "missing");
    let mut v = valid();
    v["X"] = json!(null);
    has(&msg("bind", &v), "X", "null");
    let mut v = valid();
    v["X"] = json!([null]);
    has(&msg("bind", &v), "X[0]", "null");
    let mut v = valid();
    v["X"] = json!([[null, 0]]);
    has(&msg("bind", &v), "X[0][0]", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("Y");
    has(&msg("bind", &v), "Y", "missing");
    has(
        &msg("fractional_power", &json!({"Y":[[1,0]]})),
        "alpha",
        "missing",
    );
    has(
        &msg("fractional_power", &json!({"Y":[[1,0]],"alpha":null})),
        "alpha",
        "null",
    );
    has(&msg("bundle", &json!({})), "hvs", "missing");
    has(&msg("bundle", &json!({"hvs":null})), "hvs", "null");
    has(
        &msg("bundle", &json!({"hvs":[[[1,0]]],"weights":null})),
        "weights",
        "null",
    );
    has(
        &msg("bundle", &json!({"hvs":[[[1,0]]],"weights":[null]})),
        "weights[0]",
        "null",
    );
    has(
        &msg("cleanup", &json!({"codebook":[[[1,0]]]})),
        "query",
        "missing",
    );
    has(
        &msg("cleanup", &json!({"query":[[1,0]],"codebook":null})),
        "codebook",
        "null",
    );
}
#[test]
fn non_object_and_core_bundle_zero_cancellation() {
    non_object("bind");
    // Exact cancellation (or all-zero input) silently returned a zero
    // "normalized" bundle.
    has(
        &msg("bundle", &json!({"hvs":[[[1,0]],[[-1,0]]]})),
        "bundle",
        "zero",
    );
    has(&msg("bundle", &json!({"hvs":[[[0,0]]]})), "bundle", "zero");
    assert!(handle_op("bundle", &json!({"hvs":[[[1,0]],[[0,1]]]})).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "dimension in 1..=8192",
        "alpha in [-1000000, 1000000]",
        "bundle result non-zero",
        "weights length matches hvs",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "bind",
        r#"{"op":"bind","input":{"X":[[1,0]],"X":[[1,0]],"Y":[[1,0]]}}"#,
    );
}
