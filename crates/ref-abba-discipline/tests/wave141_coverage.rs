//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_abba_discipline::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-abba-discipline"))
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
    let o = handle_op("audit", &json!({"text":"## 0. Claim Discipline\nClaim-state: proven\nABBA3^5 local operator instruction not an established external term","id":"rfc1"})).unwrap();
    assert_eq!(o["has_claim_discipline_section"], json!(true));
    assert_eq!(o["declares_abba3_5_local"], json!(true));
    assert!(o["present_lenses"]
        .as_array()
        .unwrap()
        .contains(&json!("claim_state")));
    let o = handle_op("report", &json!({"expected_count":1,"rows":[{"path":"a.md","has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[]}]})).unwrap();
    assert_eq!(o["passed"], json!(true));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    let m = msg("audit", &json!({"text":"x","id":"a\u{e0100}"}));
    assert!(m.contains("id"), "{m}");
    let m = msg(
        "report",
        &json!({"rows":[{"path":"a\u{3164}.md","has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[]}]}),
    );
    assert!(m.contains("rows[0].path"), "{m}");
    let op = format!("x\u{e0100}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("audit", &json!({})).contains("missing"));
    let m = msg("audit", &json!({"text":null}));
    assert!(m.contains("text") && m.contains("null"), "{m}");
    let m = msg("audit", &json!({"text":1}));
    assert!(m.contains("text") && m.contains("number"), "{m}");
    let m = msg("audit", &json!({"text":"x","exists":"y"}));
    assert!(m.contains("exists") && m.contains("string"), "{m}");
    let m = msg("report", &json!({"rows":null}));
    assert!(m.contains("rows") && m.contains("null"), "{m}");
    let m = msg(
        "report",
        &json!({"rows":[{"path":"a.md","has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[null]}]}),
    );
    assert!(
        m.contains("rows[0].missing_lenses[0]") && m.contains("null"),
        "{m}"
    );
    let m = msg(
        "report",
        &json!({"rows":[{"path":"a.md","declares_abba3_5_local":true,"missing_lenses":[]}]}),
    );
    assert!(
        m.contains("rows[0].has_claim_discipline_section") && m.contains("missing"),
        "{m}"
    );
    let m = msg("report", &json!({"rows":[],"expected_count":"x"}));
    assert!(m.contains("expected_count") && m.contains("string"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("audit");
    let m = msg("report", &json!({"rows":["x"]}));
    assert!(m.contains("rows[0]") && m.contains("string"), "{m}");
    let m = msg(
        "report",
        &json!({"rows":[{"path":"a.md","has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[],"bogus":1}]}),
    );
    assert!(m.contains("rows[0]") && m.contains("bogus"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical identity",
        "string or null",
        "boolean or null",
        "integer or null",
        "unique row paths",
        "known lens names",
        "10000000 total row path text",
        "present and missing disjoint",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"audit\",\"\\u006fp\":\"audit\",\"input\":{\"text\":\"x\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"audit\",\"input\":{\"text\":\"x\",\"text\":\"y\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
