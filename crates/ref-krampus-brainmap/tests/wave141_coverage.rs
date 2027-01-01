//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_krampus_brainmap::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-brainmap"))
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
fn valid_semantics_preserved_wave141() {
    let o = handle_op("full_features", &json!({"operator":{"visceral_ratio":1}})).unwrap();
    assert_eq!(o["features"]["visceral_ratio"], json!(1));
    let o = handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":2}}),
    )
    .unwrap();
    assert_eq!(o["master"]["visceral_ratio"], json!(2.0));
    let o = handle_op("brain_xyz", &json!({"master":{"visceral_ratio":1}})).unwrap();
    assert_eq!(o["x"], json!(8.0));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    let m = msg("full_features", &json!({"operator":{"a\u{e0100}":1}}));
    assert!(m.contains("operator"), "{m}");
    let m = msg("full_features", &json!({"operator":{"bad\u{3164}":-1}}));
    assert!(!m.contains('\u{3164}'), "leaked {m:?}");
    let op = format!("x\u{e0100}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    let m = msg("master_vector", &json!({"features":{"bogus_feature":1}}));
    assert!(m.contains("bogus_feature"), "{m}");
    let m = msg("brain_xyz", &json!({"master":{"bogus_feature":1}}));
    assert!(m.contains("bogus_feature"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("full_features", &json!({"operator":null}));
    assert!(m.contains("operator") && m.contains("null"), "{m}");
    let m = msg("full_features", &json!({"operator":{"x":"1"}}));
    assert!(m.contains("operator.x") && m.contains("string"), "{m}");
    let m = msg("master_vector", &json!({}));
    assert!(m.contains("features") && m.contains("missing"), "{m}");
    let m = msg("master_vector", &json!({"features":null}));
    assert!(m.contains("features") && m.contains("null"), "{m}");
    let m = msg("master_vector", &json!({"features":{},"text":1}));
    assert!(m.contains("text") && m.contains("number"), "{m}");
    let m = msg("brain_xyz", &json!({}));
    assert!(m.contains("master") && m.contains("missing"), "{m}");
    let m = msg("brain_xyz", &json!({"master":{"visceral_ratio":null}}));
    assert!(
        m.contains("master.visceral_ratio") && m.contains("null"),
        "{m}"
    );
}
#[test]
fn non_object_and_section_shape_named() {
    shape_named("brain_xyz");
    let m = msg("full_features", &json!({"operator":[1]}));
    assert!(m.contains("operator") && m.contains("array"), "{m}");
    let m = msg("master_vector", &json!({"features":[1]}));
    assert!(m.contains("features") && m.contains("array"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "at least one feature section",
        "canonical feature keys",
        "10000000 total feature key text",
        "known master source features only",
        "known master features only",
        "integers within 2^53",
        "features required unless text is blank",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"brain_xyz\",\"\\u006fp\":\"brain_xyz\",\"input\":{\"master\":{}}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"full_features\",\"input\":{\"operator\":{\"x\":1,\"x\":2}}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
