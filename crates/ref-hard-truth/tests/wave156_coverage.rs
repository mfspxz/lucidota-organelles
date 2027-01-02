//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hard_truth::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hard-truth"))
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

#[test]
fn valid_semantics_preserved_wave156() {
    let r = handle_op("words", &json!({"text": "Don't stop, believer!"})).unwrap();
    assert_eq!(r["words"], json!(["don't", "stop", "believer"]));
    let r = handle_op("softmax", &json!({"scores": [0.0, 0.0]})).unwrap();
    assert_eq!(r["probabilities"], json!([0.5, 0.5]));
    let r = handle_op("parse_iso", &json!({"text": "1970-01-01T00:00:00Z"})).unwrap();
    assert_eq!(r["epoch"], json!(0.0));
    let r = handle_op("parse_vector", &json!({"text": "[1, 2.5, -3]"})).unwrap();
    assert_eq!(r["vector"], json!([1.0, 2.5, -3.0]));
    // Empty text / garbage stay null (pinned).
    assert!(handle_op("parse_vector", &json!({"text": ""})).unwrap()["vector"].is_null());
    assert!(
        handle_op("parse_vector", &json!({"text": "not,numbers"})).unwrap()["vector"].is_null()
    );
    // Text content is data: invisible/control content tokenizes as-is.
    assert!(handle_op("words", &json!({"text": "a\u{e0100} b\n"})).is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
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
    let mut v = json!({"text": "hi"});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg("words", &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    // Sample label identity carrying extended invisibles is rejected.
    has(
        &msg(
            "train_hinge",
            &json!({"samples": [{"text": "hi there", "label": "a\u{e0100}"}], "epochs": 1}),
        ),
        "label",
        "invisible",
    );
}

#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("words", &json!({})), "text", "missing");
    has(&msg("words", &json!({"text": null})), "text", "null");
    has(&msg("words", &json!({"text": 1})), "text", "number");
    has(&msg("softmax", &json!({})), "scores", "missing");
    has(&msg("softmax", &json!({"scores": null})), "scores", "null");
    has(&msg("softmax", &json!({"scores": "x"})), "scores", "string");
    has(
        &msg("softmax", &json!({"scores": [1.0, "2"]})),
        "scores[1]",
        "string",
    );
    has(
        &msg("stylometry", &json!({"text": "hi", "dim": null})),
        "dim",
        "null",
    );
    has(
        &msg("stylometry", &json!({"text": "hi", "dim": "96"})),
        "dim",
        "string",
    );
    has(
        &msg("train_hinge", &json!({"epochs": 1})),
        "samples",
        "missing",
    );
    has(
        &msg("train_hinge", &json!({"samples": null})),
        "samples",
        "null",
    );
    has(
        &msg("train_hinge", &json!({"samples": [{"label": "a"}]})),
        "text",
        "missing",
    );
    has(
        &msg("train_hinge", &json!({"samples": [{"text": "hi"}]})),
        "label",
        "missing",
    );
    has(
        &msg("lsm_score", &json!({"b": {"pronoun": 0.1}})),
        "a",
        "missing",
    );
    has(
        &msg("lsm_score", &json!({"a": null, "b": {"pronoun": 0.1}})),
        "a",
        "null",
    );
}

#[test]
fn non_object_and_core_parse_vector_empty_list() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("words", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // Core defect: the empty list literal "[]" parsed as garbage (null),
    // indistinguishable from unparseable text.
    assert_eq!(
        handle_op("parse_vector", &json!({"text": "[]"})).unwrap()["vector"],
        json!([])
    );
    assert_eq!(
        handle_op("parse_vector", &json!({"text": "[ ]"})).unwrap()["vector"],
        json!([])
    );
    assert!(handle_op("parse_vector", &json!({"text": "[1,]"})).unwrap()["vector"].is_null());
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "empty list"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let from_file: serde_json::Value =
        serde_json::from_str(include_str!("../manifests/hard-truth.v1.json")).unwrap();
    assert_eq!(
        from_file["contracts"][0]["mutation_class"],
        json!("read_only"),
        "{from_file}"
    );
    assert!(
        from_file["description"]
            .as_str()
            .unwrap()
            .contains("invisible"),
        "{from_file}"
    );
}

#[test]
fn cli_duplicate_keys_rejected() {
    let p = ["{\"op\":\"words\",\"\\u006fp\":\"words\",\"input\":{}}"].concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"words","input":{"text":"hi","t\u0065xt":"yo"}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
