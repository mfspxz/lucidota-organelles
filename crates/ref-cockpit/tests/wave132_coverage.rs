//! Wave132 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_cockpit::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cockpit"))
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

#[test]
fn valid_semantics_preserved_wave132() {
    let o = handle_op("metrics", &json!({"claims_with_evidence": 3, "total_claims_emitted": 4, "displayed_ok": 9, "unknown_displayed_as_ok": 1, "exports_missing_audit_step": 2})).unwrap();
    assert_eq!(o["anti_slop_ratio"], json!(0.75));
    assert_eq!(o["cockpit_honesty"], json!(0.9));
    assert_eq!(o["audit_debt"], json!(2));
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
    // Variation-selector supplement / Hangul filler / braille blank
    // leaked through error echoes; truncation had no marker.
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let mut v = json!({"claims_with_evidence": 3, "total_claims_emitted": 4, "displayed_ok": 9, "unknown_displayed_as_ok": 1, "exports_missing_audit_step": 2});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("metrics", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_field_errors_distinct() {
    let base = json!({"claims_with_evidence": 3, "total_claims_emitted": 4, "displayed_ok": 9, "unknown_displayed_as_ok": 1, "exports_missing_audit_step": 2});
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("displayed_ok");
    let missing = handle_op("metrics", &v).unwrap_err();
    let mut v = base.clone();
    v["displayed_ok"] = json!(null);
    let null = handle_op("metrics", &v).unwrap_err();
    let mut v = base.clone();
    v["displayed_ok"] = json!("9");
    let mistyped = handle_op("metrics", &v).unwrap_err();
    let mut v = base;
    v["displayed_ok"] = json!(9.0);
    let float = handle_op("metrics", &v).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("displayed_ok"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    assert!(float.message.contains("number"), "{}", float.message);
}

#[test]
fn manifest_mutation_class_schema_and_file_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let cwe = &m.contracts[0].input_schema["properties"]["claims_with_evidence"];
    assert_eq!(
        cwe["maximum"],
        json!(18446744073709551615u64),
        "u64 bound undeclared: {cwe}"
    );
    assert!(
        cwe["description"]
            .as_str()
            .unwrap_or("")
            .contains("<= total_claims_emitted"),
        "cross-field bound undeclared: {cwe}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/cockpit.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"metrics","op":"metrics","input":{"claims_with_evidence":3,"total_claims_emitted":4,"displayed_ok":9,"unknown_displayed_as_ok":1,"exports_missing_audit_step":2}}"#[..],
        &br#"{"op":"metrics","input":{"claims_with_evidence":3,"claims_with_evidence":4,"total_claims_emitted":4,"displayed_ok":9,"unknown_displayed_as_ok":1,"exports_missing_audit_step":2}}"#[..],
        &br#"{"op":"metrics","input":{"claims_with_evidence":3,"total_claims_emitted":4,"displayed_ok":9,"unknown_displayed_as_ok":1,"exports_missing_audit_step":2,"displayed\u005fok":9}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"metrics","input":{"claims_with_evidence":3,"total_claims_emitted":4,"displayed_ok":9,"unknown_displayed_as_ok":1,"exports_missing_audit_step":2}}"#);
    assert!(ok, "{out}");
}

#[test]
fn non_object_input_shape_named() {
    // Non-object inputs were all "object required": the actual shape
    // (array/null/string/number/boolean) was masked.
    for (v, shape) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(42), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("metrics", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
