//! Wave139 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_patternalysis::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-patternalysis"))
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

#[test]
fn valid_semantics_preserved_wave139() {
    let o = handle_op(
        "digest",
        &json!({"rows":[{"file":"a.rs","finding":"bad thing"}]}),
    )
    .unwrap();
    assert_eq!(o["real_count"], json!(1));
    let o = handle_op("retry_policy", &json!({"attempt":0,"status":429})).unwrap();
    assert_eq!(o["sleep_secs"], json!(4));
    let o = handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":1,"digest":"a.rs: bad"}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    let o = handle_op("lenses", &json!({})).unwrap();
    assert_eq!(o["lenses"].as_array().unwrap().len(), 20);
}

#[test]
fn extended_invisibles_masked_marked_and_identity() {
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
    // Extended-invisible lookalike file evaded canonical identity.
    let e = handle_op(
        "digest",
        &json!({"rows":[{"file":"a\u{e0100}.rs","finding":"x"}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("rows[0].file"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    let e = handle_op("digest", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("rows"),
        "{}",
        e.message
    );
    let e = handle_op("digest", &json!({"rows":null})).unwrap_err();
    assert!(
        e.message.contains("rows") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("digest", &json!({"rows":[{"finding":"x"}]})).unwrap_err();
    assert!(
        e.message.contains("rows[0].file") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("digest", &json!({"rows":[{"file":"a.rs","finding":null}]})).unwrap_err();
    assert!(
        e.message.contains("rows[0].finding") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("digest", &json!({"rows":["x"]})).unwrap_err();
    assert!(
        e.message.contains("rows[0]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("payload", &json!({"real_count":0,"digest":""})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("lens_index"),
        "{}",
        e.message
    );
    let e = handle_op(
        "payload",
        &json!({"lens_index":null,"real_count":0,"digest":""}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("lens_index") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("retry_policy", &json!({"status":200})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("attempt"),
        "{}",
        e.message
    );
    let e = handle_op("retry_policy", &json!({"attempt":"x","status":200})).unwrap_err();
    assert!(
        e.message.contains("attempt") && e.message.contains("string"),
        "{}",
        e.message
    );
}

#[test]
fn non_object_shape_named() {
    shape_named("digest");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let m = serde_json::to_value(manifest()).unwrap();
    let retry = m["contracts"][3]["input_schema"].to_string();
    assert!(retry.contains("integer or null"), "{retry}");
    let digest = m["contracts"][0]["input_schema"].to_string();
    assert!(digest.contains("10000000"), "{digest}");
}

#[test]
fn cli_duplicate_keys_rejected() {
    let payload = "{\"op\":\"lenses\",\"\\u006fp\":\"lenses\",\"input\":{}}";
    let (ok, _o, err) = run_bin(payload.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
