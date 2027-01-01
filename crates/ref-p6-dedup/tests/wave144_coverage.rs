//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_p6_dedup::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-p6-dedup"))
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
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave144() {
    let o = handle_op(
        "canonical_key",
        &json!({"model":"GPT","config":"{\"b\":1,\"a\":2}"}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("gpt"));
    assert_eq!(o["config"], json!("{\"a\":2,\"b\":1}"));
    let o = handle_op("group_by_hash", &json!({"refs":[{"content_sha256":"h","chunk_id":"b"},{"content_sha256":"h","chunk_id":"a"}]})).unwrap();
    assert_eq!(o["tasks"][0]["rep_chunk_id"], json!("a"));
    let o = handle_op("is_filtered", &json!({"text":"---","scope":"separators"})).unwrap();
    assert_eq!(o["filtered"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "canonical_key",
        &json!({"model":"m","config":"{}","bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "canonical_key",
        &json!({"model":"m\u{e0100}","config":"{}"})
    )
    .is_err());
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs":[{"content_sha256":"h","chunk_id":"a\u{3164}"}]})
    )
    .is_err());
    assert!(handle_op("fan_out", &json!({"members":["a\u{2800}"],"rep_chunk_id":"a","content_sha256":"h","model":"m","config":"{}"})).is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(
        &msg("canonical_key", &json!({"config":"{}"})),
        "model",
        "missing",
    );
    has(
        &msg("canonical_key", &json!({"model":"m","config":null})),
        "config",
        "null",
    );
    has(&msg("group_by_hash", &json!({"refs":null})), "refs", "null");
    has(
        &msg("group_by_hash", &json!({"refs":"x"})),
        "refs",
        "string",
    );
    has(
        &msg("group_by_hash", &json!({"refs":[null]})),
        "refs[0]",
        "null",
    );
    has(
        &msg("group_by_hash", &json!({"refs":[{"content_sha256":"h"}]})),
        "chunk_id",
        "missing",
    );
    has(
        &msg(
            "group_by_hash",
            &json!({"refs":[{"content_sha256":"h","chunk_id":null}]}),
        ),
        "chunk_id",
        "null",
    );
    has(
        &msg(
            "fan_out",
            &json!({"members":[null],"rep_chunk_id":"a","content_sha256":"h","model":"m","config":"{}"}),
        ),
        "members[0]",
        "null",
    );
    has(
        &msg("is_filtered", &json!({"scope":"whitespace"})),
        "text",
        "missing",
    );
    has(
        &msg("is_filtered", &json!({"text":"x","scope":null})),
        "scope",
        "null",
    );
    has(
        &msg("is_filtered", &json!({"text":"x","scope":1})),
        "scope",
        "number",
    );
}
#[test]
fn non_object_and_core_duplicate_config_keys() {
    shape_named("canonical_key");
    // Duplicate keys inside the config string were silently last-wins,
    // so {"a":1,"a":2} canonicalized identically to {"a":2}.
    has(
        &msg(
            "canonical_key",
            &json!({"model":"m","config":"{\"a\":1,\"a\":2}"}),
        ),
        "duplicate",
        "config",
    );
    has(
        &msg(
            "canonical_key",
            &json!({"model":"m","config":"{\"a\":{\"b\":1,\"b\":2}}"}),
        ),
        "duplicate",
        "config",
    );
    has(
        &msg(
            "canonical_key",
            &json!({"model":"m","config":"{\"a\":1,\"\\u0061\":2}"}),
        ),
        "duplicate",
        "config",
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical model identity",
        "duplicate config keys rejected",
        "config canonical sorted keys",
        "unique chunk_id",
        "10000000 total ref text",
        "unique members",
        "rep_chunk_id must be a member",
        "10000000 fan_out row payload",
        "scope whitespace or separators",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("canonical_key", "{\"model\":\"m\",\"config\":\"{}\"}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"canonical_key","input":{"model":"m","model":"n","config":"{}"}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
