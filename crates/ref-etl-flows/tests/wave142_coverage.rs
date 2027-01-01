//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_etl_flows::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-etl-flows"))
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
fn echo_masked(op: &str) {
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
    let _ = op;
}

#[test]
fn valid_semantics_preserved_wave142() {
    let o = handle_op(
        "accounting",
        &json!({"items_in":3,"outcomes":2,"unchanged_skipped":1}),
    )
    .unwrap();
    assert_eq!(o["holds"], json!(true));
    let o = handle_op(
        "guard_verdict",
        &json!({"checks":[{"status":"Passed","extra":1}]}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("Pass"));
    // Unavailable is not a harness gap (pinned); non-gating failure releases.
    let o = handle_op(
        "harness_verdict",
        &json!({"suites":[{"status":"Unavailable","gating":true},{"status":"Failed"}]}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("Released"));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    echo_masked("accounting");
    let m = msg(
        "guard_verdict",
        &json!({"checks":[{"status":"Passed","id":"a\u{e0100}"}]}),
    );
    assert!(m.contains("checks[0].id"), "{m}");
    let m = msg(
        "guard_verdict",
        &json!({"checks":[{"status":"Bogus\u{3164}"}]}),
    );
    assert!(
        !m.contains('\u{3164}') && m.contains("checks[0].status"),
        "{m}"
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("accounting", &json!({"outcomes":1,"unchanged_skipped":0}));
    assert!(m.contains("items_in") && m.contains("missing"), "{m}");
    let m = msg(
        "accounting",
        &json!({"items_in":null,"outcomes":1,"unchanged_skipped":0}),
    );
    assert!(m.contains("items_in") && m.contains("null"), "{m}");
    let m = msg(
        "accounting",
        &json!({"items_in":"1","outcomes":1,"unchanged_skipped":0}),
    );
    assert!(m.contains("items_in") && m.contains("string"), "{m}");
    let m = msg("guard_verdict", &json!({"checks":[{}]}));
    assert!(
        m.contains("checks[0].status") && m.contains("missing"),
        "{m}"
    );
    let m = msg("guard_verdict", &json!({"checks":[{"status":null}]}));
    assert!(m.contains("checks[0].status") && m.contains("null"), "{m}");
    let m = msg(
        "harness_verdict",
        &json!({"suites":[{"status":"Passed","gating":"yes"}]}),
    );
    assert!(
        m.contains("suites[0].gating") && m.contains("string"),
        "{m}"
    );
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("accounting");
    let m = msg("guard_verdict", &json!({"checks":["x"]}));
    assert!(m.contains("checks[0]") && m.contains("string"), "{m}");
    let m = msg("guard_verdict", &json!({"checks":null}));
    assert!(m.contains("checks") && m.contains("null"), "{m}");
    let m = msg(
        "harness_verdict",
        &json!({"suites":[{"status":"Passed","id":1}]}),
    );
    assert!(m.contains("suites[0].id") && m.contains("number"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical identity",
        "unique id",
        "extra element fields pass through",
        "4096 serialized element cap",
        "10000000 total element size",
        "status required",
        "gating defaults to false",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    assert_eq!(
        m["contracts"][1]["input_schema"]["properties"]["checks"]["items"]["required"],
        json!(["status"])
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"accounting\",\"\\u006fp\":\"accounting\",\"input\":{\"items_in\":1,\"outcomes\":1,\"unchanged_skipped\":0}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"guard_verdict\",\"input\":{\"checks\":[{\"status\":\"Passed\",\"status\":\"Failed\"}]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
