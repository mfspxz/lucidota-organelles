//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_mass_extraction::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mass-extraction"))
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
    json!({"text": "noise {\"a\": 1} tail"})
}
#[test]
fn valid_semantics_preserved_wave151() {
    assert_eq!(
        handle_op("extract_json", &valid()).unwrap()["object"],
        json!({"a": 1})
    );
    let v = handle_op("chunk_records", &json!({"records":[1,2,3],"chunk_size":2})).unwrap();
    assert_eq!(v["chunks"], json!([[1, 2], [3]]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("extract_json", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let v = json!({"records":[],"labels":[],"source_file":bad,"source_sha":"s"});
        assert!(
            handle_op("merge_labels", &v).is_err(),
            "{bad:?} source accepted"
        );
        let v = json!({"records":[{"id":"r1"}],"labels":[{"id":bad}],
                       "source_file":"f","source_sha":"s"});
        assert!(
            handle_op("merge_labels", &v).is_err(),
            "{bad:?} label id accepted"
        );
        let v = json!({"records":[{"id":"r1","claim_codes":[bad]}],"labels":[],
                       "source_file":"f","source_sha":"s"});
        assert!(
            handle_op("merge_labels", &v).is_err(),
            "{bad:?} claim code accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("extract_json", &json!({})), "text", "missing");
    has(&msg("extract_json", &json!({"text":null})), "text", "null");
    has(
        &msg("chunk_records", &json!({"chunk_size":2})),
        "records",
        "missing",
    );
    has(
        &msg("chunk_records", &json!({"records":null,"chunk_size":2})),
        "records",
        "null",
    );
    has(
        &msg("chunk_records", &json!({"records":[]})),
        "chunk_size",
        "missing",
    );
    has(
        &msg("chunk_records", &json!({"records":[],"chunk_size":null})),
        "chunk_size",
        "null",
    );
    has(
        &msg(
            "merge_labels",
            &json!({"records":[],"labels":[],"source_sha":"s"}),
        ),
        "source_file",
        "missing",
    );
    has(
        &msg(
            "merge_labels",
            &json!({"records":[],"labels":[],"source_file":null,"source_sha":"s"}),
        ),
        "source_file",
        "null",
    );
    has(
        &msg(
            "merge_labels",
            &json!({"records":null,"labels":[],"source_file":"f","source_sha":"s"}),
        ),
        "records",
        "null",
    );
    has(
        &msg(
            "merge_labels",
            &json!({"records":[],"labels":[null],"source_file":"f","source_sha":"s"}),
        ),
        "labels[0]",
        "null",
    );
    has(
        &msg(
            "merge_labels",
            &json!({"records":[null],"labels":[],"source_file":"f","source_sha":"s"}),
        ),
        "records[0]",
        "null",
    );
}
#[test]
fn non_object_and_core_duplicate_keys_extracted() {
    non_object("extract_json");
    // Duplicate keys in extracted JSON silently last-won.
    let v = handle_op("extract_json", &json!({"text": "{\"a\":1,\"a\":2}"})).unwrap();
    assert_eq!(v["object"], json!(null), "{v}");
    let v = handle_op("extract_jsonl", &json!({"text": "{\"a\":1,\"a\":2}"})).unwrap();
    assert_eq!(v["records"], json!([]), "{v}");
    let v = handle_op("extract_json", &json!({"text": "{\"a\":1,\"b\":2}"})).unwrap();
    assert_eq!(v["object"], json!({"a":1,"b":2}));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text <=1000000 chars",
        "duplicate object keys rejected",
        "chunk_size integer >= 1",
        "ids non-blank unpadded <=4096 no invisible/control",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "extract_json",
        r#"{"op":"extract_json","input":{"text":"{}","text":"{}"}}"#,
    );
}
