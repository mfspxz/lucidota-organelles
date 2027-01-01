//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ontology_414::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ontology-414"))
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
    let v = handle_op("lookup", &json!({"symbol":"FACT_OBSERVED"})).unwrap();
    assert_eq!(v["index"], json!(1));
    let v = handle_op("symbols", &json!({"offset":1000,"limit":5})).unwrap();
    assert_eq!(v["symbols"], json!([]));
    let v = handle_op("count", &json!({})).unwrap();
    assert_eq!(v["symbols"], json!(414));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "lookup",
        &json!({"symbol":"FACT_OBSERVED","bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op("lookup", &json!({"symbol":"FACT\u{e0100}_OBSERVED"})).is_err());
    assert!(handle_op("lookup", &json!({"symbol":"FACT\u{3164}\u{2800}_OBSERVED"})).is_err());
    assert!(handle_op("block", &json!({"name":"Logic &\u{034f} Code"})).is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("lookup", &json!({})), "symbol", "missing");
    has(&msg("lookup", &json!({"symbol":null})), "symbol", "null");
    has(&msg("lookup", &json!({"symbol":1})), "symbol", "number");
    has(&msg("block", &json!({})), "name", "missing");
    has(&msg("block", &json!({"name":null})), "name", "null");
    has(&msg("symbols", &json!({"offset":null})), "offset", "null");
    has(&msg("symbols", &json!({"limit":"x"})), "limit", "string");
    has(&msg("symbols", &json!({"offset":-1})), "offset", "number");
    has(
        &msg("symbols", &json!({"offset":9007199254740993u64})),
        "offset",
        "2^53",
    );
}
#[test]
fn non_object_and_core_nfc_identity() {
    shape_named("lookup");
    // NFD spelling of the one non-ASCII symbol missed its NFC identity.
    let nfc = handle_op(
        "lookup",
        &json!({"symbol":"THOUGHT_TERMINATING_CLICH\u{c9}"}),
    )
    .unwrap();
    let nfd = handle_op(
        "lookup",
        &json!({"symbol":"THOUGHT_TERMINATING_CLICHE\u{301}"}),
    )
    .unwrap();
    assert_eq!(nfd["index"], nfc["index"], "{nfd} vs {nfc}");
    assert!(nfd["index"].is_number(), "{nfd}");
    assert_eq!(nfd["symbol"], json!("THOUGHT_TERMINATING_CLICH\u{c9}"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical symbol identity",
        "NFC",
        "offset beyond total returns empty",
        "limit at most 414",
        "integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("lookup", "{\"symbol\":\"FACT_OBSERVED\"}");
    let (ok, _o, err) = run_bin(br#"{"op":"lookup","input":{"symbol":"A","symbol":"B"}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
