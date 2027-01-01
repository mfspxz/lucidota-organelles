//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_delegate::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-delegate"))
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
    let o = handle_op(
        "prompt",
        &json!({"task":"do x","kind":"slice","ontology":{},"files":["a.rs"]}),
    )
    .unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("FILES: a.rs"));
    let o = handle_op("sha", &json!({"text":""})).unwrap();
    assert_eq!(
        o["sha256"],
        json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    );
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/r.json"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/r.json"));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    let m = msg(
        "prompt",
        &json!({"task":"t","kind":"k\u{e0100}","ontology":{}}),
    );
    assert!(m.contains("kind"), "{m}");
    let m = msg(
        "prompt",
        &json!({"task":"t","kind":"k","ontology":{},"files":["a\u{3164}.rs"]}),
    );
    assert!(m.contains("files[0]"), "{m}");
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
    let m = msg("prompt", &json!({"kind":"k","ontology":{}}));
    assert!(m.contains("task") && m.contains("missing"), "{m}");
    let m = msg("prompt", &json!({"task":null,"kind":"k","ontology":{}}));
    assert!(m.contains("task") && m.contains("null"), "{m}");
    let m = msg("prompt", &json!({"task":"t","kind":"k"}));
    assert!(m.contains("ontology") && m.contains("missing"), "{m}");
    let m = msg("prompt", &json!({"task":"t","kind":"k","ontology":null}));
    assert!(m.contains("ontology") && m.contains("null"), "{m}");
    let m = msg(
        "prompt",
        &json!({"task":"t","kind":"k","ontology":{},"files":[null]}),
    );
    assert!(m.contains("files[0]") && m.contains("null"), "{m}");
    let m = msg("sha", &json!({}));
    assert!(m.contains("text") && m.contains("missing"), "{m}");
    let m = msg("parse_result", &json!({"subreceipt":{}}));
    assert!(m.contains("stdout") && m.contains("missing"), "{m}");
    let m = msg("parse_result", &json!({"stdout":"x","subreceipt":null}));
    assert!(m.contains("subreceipt") && m.contains("null"), "{m}");
}
#[test]
fn non_object_ontology_dup_and_shape() {
    shape_named("prompt");
    let m = msg(
        "prompt",
        &json!({"task":"t","kind":"k","ontology":"{\"a\":1,\"a\":2}"}),
    );
    assert!(m.contains("ontology") && m.contains("duplicate"), "{m}");
    let m = msg("prompt", &json!({"task":"t","kind":"k","ontology":"[1]"}));
    assert!(m.contains("ontology") && m.contains("array"), "{m}");
    let m = msg("parse_result", &json!({"stdout":"x","subreceipt":[1]}));
    assert!(m.contains("subreceipt") && m.contains("array"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical kind identity",
        "ontology object or JSON-object string",
        "duplicate keys in ontology string rejected",
        "canonical comma-free file paths",
        "unique files",
        "subreceipt object payload at most 4096",
        "receipt path canonical identity",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let onto = &m["contracts"][0]["input_schema"]["properties"]["ontology"];
    assert!(
        onto.get("description").is_some(),
        "ontology bare schema: {onto}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"sha\",\"\\u006fp\":\"sha\",\"input\":{\"text\":\"x\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
