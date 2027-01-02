//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_epistemic::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-epistemic"))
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
    json!({"label":"FACT","confidence_bps":9000,"authority_class":"fs",
           "rationale":"r","evidence_refs":["sha256:x"]})
}
#[test]
fn valid_semantics_preserved_wave151() {
    let v = handle_op("certainty", &valid()).unwrap();
    assert_eq!(v["label"], json!("FACT"));
    assert_eq!(v["confidence_bps"], json!(9000));
    assert_eq!(
        handle_op("normalize_flag", &json!({"value":" fact "})).unwrap()["label"],
        json!("FACT")
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("certainty", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let mut v = valid();
        v["authority_class"] = json!(bad);
        assert!(
            handle_op("certainty", &v).is_err(),
            "{bad:?} authority accepted"
        );
        let mut v = valid();
        v["evidence_refs"] = json!([bad]);
        assert!(handle_op("certainty", &v).is_err(), "{bad:?} ref accepted");
        assert!(handle_op("normalize_flag", &json!({"value": format!("FACT{bad}")})).is_err());
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("certainty", &json!({})), "label", "missing");
    let mut v = valid();
    v["label"] = json!(null);
    has(&msg("certainty", &v), "label", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("confidence_bps");
    has(&msg("certainty", &v), "confidence_bps", "missing");
    let mut v = valid();
    v["confidence_bps"] = json!(null);
    has(&msg("certainty", &v), "confidence_bps", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("authority_class");
    has(&msg("certainty", &v), "authority_class", "missing");
    let mut v = valid();
    v["rationale"] = json!(null);
    has(&msg("certainty", &v), "rationale", "null");
    let mut v = valid();
    v["evidence_refs"] = json!(null);
    has(&msg("certainty", &v), "evidence_refs", "null");
    let mut v = valid();
    v["evidence_refs"] = json!([null]);
    has(&msg("certainty", &v), "evidence_refs[0]", "null");
    let mut v = valid();
    v["generated_at"] = json!(null);
    has(&msg("certainty", &v), "generated_at", "null");
    has(
        &msg("filesystem_observation", &json!({})),
        "sha256",
        "missing",
    );
    has(
        &msg(
            "filesystem_observation",
            &json!({"sha256":null,"path":"/x"}),
        ),
        "sha256",
        "null",
    );
}
#[test]
fn non_object_and_core_timestamp_offset() {
    non_object("certainty");
    // UTC offsets like +99:99 were accepted as timestamps.
    for bad in [
        "2026-01-01T00:00:00+99:99",
        "2026-01-01T00:00:00+00:60",
        "2026-01-01T00:00:00+14:01",
    ] {
        let mut v = valid();
        v["generated_at"] = json!(bad);
        has(&msg("certainty", &v), "generated_at", "calendar-valid");
    }
    let mut v = valid();
    v["generated_at"] = json!("2026-01-01T00:00:00+05:30");
    assert!(handle_op("certainty", &v).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "confidence_bps in [0, 10000]",
        "evidence_refs non-blank unpadded <=4096 no invisible/control",
        "rationale capped 512 chars",
        "generated_at calendar-valid ISO",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "certainty",
        r#"{"op":"certainty","input":{"label":"FACT","label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":"r"}}"#,
    );
}
