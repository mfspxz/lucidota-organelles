//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_poikilotherm::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-poikilotherm"))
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
    let o = handle_op("c_to_k", &json!({"celsius":0})).unwrap();
    assert_eq!(o["kelvin"], json!(273.15));
    let o = handle_op("rate", &json!({"temp_k":298.15,"rho_25":0})).unwrap();
    assert_eq!(o["rate"], json!(0.0));
    let o = handle_op("activity", &json!({"temp_c":25})).unwrap();
    let a = o["activity"].as_f64().unwrap();
    assert!((0.0..=1.0).contains(&a), "{a}");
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
    let m = msg("c_to_k", &json!({"celsius":0,"z\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("c_to_k", &json!({})).contains("missing"));
    let m = msg("c_to_k", &json!({"celsius":null}));
    assert!(m.contains("celsius") && m.contains("null"), "{m}");
    let m = msg("c_to_k", &json!({"celsius":"x"}));
    assert!(m.contains("celsius") && m.contains("string"), "{m}");
    let m = msg("rate", &json!({"temp_k":298.15,"rho_25":null}));
    assert!(m.contains("rho_25") && m.contains("null"), "{m}");
    let m = msg("activity", &json!({"temp_c":25,"samples":null}));
    assert!(m.contains("samples") && m.contains("null"), "{m}");
    let m = msg("activity", &json!({"temp_c":25,"samples":"x"}));
    assert!(m.contains("samples") && m.contains("string"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("c_to_k");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(
        s.matches("r_cal > 0").count() >= 2 && s.contains("t_low < t_high"),
        "{s}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"c_to_k\",\"\\u006fp\":\"c_to_k\",\"input\":{\"celsius\":0}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
