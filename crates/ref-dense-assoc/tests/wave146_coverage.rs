//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_dense_assoc::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-dense-assoc"))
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
    let out = handle_op("energy", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert!((out["energy"].as_f64().unwrap() + 0.8132616875182228).abs() < 1e-12);
    let out = handle_op("capacity", &json!({"d":4})).unwrap();
    assert!((out["capacity"].as_f64().unwrap() - 7.38905609893065).abs() < 1e-12);
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("capacity", &json!({"d":4,"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("capacity", &json!({"d":4,"bogus\u{3164}\u{2800}":1}));
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("energy", &json!({})), "xi", "missing");
    has(&msg("energy", &json!({"xi":null,"M":[[1]]})), "xi", "null");
    has(
        &msg("energy", &json!({"xi":[1,null],"M":[[1,0]]})),
        "xi[1]",
        "null",
    );
    has(&msg("energy", &json!({"xi":[1]})), "M", "missing");
    has(
        &msg("energy", &json!({"xi":[1,0],"M":[[1,"x"]]})),
        "M[0][1]",
        "string",
    );
    has(
        &msg("energy", &json!({"xi":[1],"M":[[1]],"beta":null})),
        "beta",
        "null",
    );
    has(&msg("retrieve", &json!({"steps":null})), "steps", "null");
    has(&msg("retrieve", &json!({"tol":"x"})), "tol", "string");
    has(&msg("capacity", &json!({})), "d", "missing");
    has(&msg("capacity", &json!({"d":null})), "d", "null");
    has(&msg("capacity", &json!({"d":"x"})), "d", "string");
    has(&msg("attention", &json!({})), "Q", "missing");
    has(&msg("store_patterns", &json!({})), "patterns", "missing");
}
#[test]
fn non_object_and_core_cancelling_dot() {
    shape_named("energy");
    // Ascending plain sum [1, 1e16, -1e16] lost the 1: score 0 not 1,
    // energy 1.5 not 0.5. Neumaier compensation preserves it.
    let out = handle_op("energy", &json!({"xi":[1,1,1],"M":[[1,1e16,-1e16]]})).unwrap();
    assert!(
        (out["energy"].as_f64().unwrap() - 0.5).abs() < 1e-12,
        "{out}"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "beta in (0,1000000] exclusive",
        "tol in (0,1000000] exclusive",
        "xi length matches M row length",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("capacity", "{\"d\":4}");
    let (ok, _o, err) = run_bin(br#"{"op":"capacity","input":{"d":4,"d":5}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
