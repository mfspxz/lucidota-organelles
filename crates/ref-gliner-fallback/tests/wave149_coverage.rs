//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_gliner_fallback::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-gliner-fallback"))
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

#[test]
fn valid_semantics_preserved_wave149() {
    let v = handle_op(
        "literal",
        &json!({"text":"Operator here","labels":["Operator"]}),
    )
    .unwrap();
    assert_eq!(v["spans"][0]["start"], json!(0));
    assert_eq!(v["spans"][0]["end"], json!(8));
    assert_eq!(
        handle_op("parse_labels", &json!({"raw":"A,B"})).unwrap()["labels"],
        json!(["A", "B"])
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("parse_labels", json!({"raw":"A"}));
    for bad in ["A\u{e0100}", "A\u{3164}\u{2800}", "A\u{034f}"] {
        assert!(
            handle_op("literal", &json!({"text":"x","labels":[bad]})).is_err(),
            "{bad:?} label accepted"
        );
        assert!(
            handle_op("extract", &json!({"text":"x","availability":bad})).is_err(),
            "{bad:?} availability accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("literal", &json!({"labels":["A"]})), "text", "missing");
    has(
        &msg("literal", &json!({"text":null,"labels":["A"]})),
        "text",
        "null",
    );
    has(
        &msg("literal", &json!({"text":1,"labels":["A"]})),
        "text",
        "number",
    );
    has(&msg("literal", &json!({"text":"x"})), "labels", "missing");
    has(
        &msg("literal", &json!({"text":"x","labels":["A",null]})),
        "labels[1]",
        "null",
    );
    has(
        &msg(
            "literal",
            &json!({"text":"x","labels":["A"],"case_sensitive":null}),
        ),
        "case_sensitive",
        "null",
    );
    has(&msg("parse_labels", &json!({"raw":null})), "raw", "null");
    has(
        &msg("extract", &json!({"text":"x","no_fallback":"x"})),
        "no_fallback",
        "string",
    );
    has(
        &msg("extract", &json!({"text":"x","generated_at":1})),
        "generated_at",
        "number",
    );
}
#[test]
fn non_object_and_core_truncation_disclosed() {
    non_object("literal");
    // Extract caps spans at 256 and labels at 64: disclose, don't hide.
    let text = "A ".repeat(300);
    let v = handle_op("extract", &json!({"text":text,"labels":["A"]})).unwrap();
    assert_eq!(v["span_count"], json!(256));
    assert_eq!(v["spans_truncated"], json!(true), "{v}");
    assert_eq!(v["labels_truncated"], json!(false), "{v}");
    let labels: Vec<String> = (0..65).map(|i| format!("L{i}")).collect();
    let v = handle_op("extract", &json!({"text":"x","labels":labels})).unwrap();
    assert_eq!(v["labels"].as_array().unwrap().len(), 64);
    assert_eq!(v["labels_truncated"], json!(true), "{v}");
    assert_eq!(v["spans_truncated"], json!(false), "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text capped 20000 chars; labels 1..=64 unique case-insensitively",
        "case_sensitive default false",
        "known code labels only",
        "raw capped 100000 chars; empty raw gives defaults",
        "model must be null; text capped 1000000 chars truncated to 20000 disclosed",
        "spans capped 256 disclosed; labels truncated to 64 disclosed",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "parse_labels",
        r#"{"op":"parse_labels","input":{"raw":"A","raw":"B"}}"#,
    );
}
