//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_indy_vector::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-indy-vector"))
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
    json!({"text":"ENTITY LAW"})
}
#[test]
fn valid_semantics_preserved_wave152() {
    let v = handle_op("tokenize", &valid()).unwrap();
    assert_eq!(v["tokens"][0]["token"], json!("ENTITY"));
    assert_eq!(v["tokens"][1]["start"], json!(7));
    let v = handle_op(
        "learning_vector",
        &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY"}]}),
    )
    .unwrap();
    assert_eq!(v["chunk_count"], json!(1));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("tokenize", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        assert!(
            handle_op("ontology_hits", &json!({"text":"ENTITY","terms":[bad]})).is_err(),
            "{bad:?} term accepted"
        );
        assert!(
            handle_op(
                "learning_vector",
                &json!({"chunks":[
            {"chunk_id":bad,"text":"ENTITY"}]})
            )
            .is_err(),
            "{bad:?} chunk_id accepted"
        );
        assert!(
            handle_op(
                "lora_rows",
                &json!({"chunks":[
            {"chunk_id":"c1","text":"ENTITY"}],"source_ref":{"title":bad}})
            )
            .is_err(),
            "{bad:?} title accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("tokenize", &json!({})), "text", "missing");
    has(&msg("tokenize", &json!({"text":null})), "text", "null");
    has(&msg("chunk", &json!({"max_tokens":2})), "text", "missing");
    has(
        &msg("chunk", &json!({"text":"a b","max_tokens":null})),
        "max_tokens",
        "null",
    );
    has(
        &msg("chunk", &json!({"text":"a b","overlap_tokens":null})),
        "overlap_tokens",
        "null",
    );
    has(
        &msg("chunk", &json!({"text":"a b","source_ref":42})),
        "source_ref",
        "number",
    );
    has(
        &msg("ontology_hits", &json!({"text":"ENTITY","terms":null})),
        "terms",
        "null",
    );
    has(
        &msg("ontology_hits", &json!({"text":"ENTITY","terms":[null]})),
        "terms[0]",
        "null",
    );
    has(&msg("learning_vector", &json!({})), "chunks", "missing");
    has(
        &msg("learning_vector", &json!({"chunks":null})),
        "chunks",
        "null",
    );
    has(
        &msg("learning_vector", &json!({"chunks":[null]})),
        "chunks[0]",
        "null",
    );
    has(
        &msg("learning_vector", &json!({"chunks":[{"text":"ENTITY"}]})),
        "chunk_id",
        "missing",
    );
    has(
        &msg(
            "learning_vector",
            &json!({"chunks":[
        {"chunk_id":null,"text":"ENTITY"}]}),
        ),
        "chunk_id",
        "null",
    );
    has(
        &msg("learning_vector", &json!({"chunks":[{"chunk_id":"c1"}]})),
        "text",
        "missing",
    );
    has(
        &msg(
            "learning_vector",
            &json!({"chunks":[
        {"chunk_id":"c1","text":null}]}),
        ),
        "text",
        "null",
    );
    has(
        &msg(
            "learning_vector",
            &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY","chunk_index":null}]}),
        ),
        "chunk_index",
        "null",
    );
    has(
        &msg("lora_rows", &json!({"chunks":[],"limit":null})),
        "limit",
        "null",
    );
}
#[test]
fn non_object_and_core_absent_chunk_index() {
    non_object("tokenize");
    // Absent chunk_index defaulted every chunk to 0, colliding in
    // HAS_CHUNK edges despite explicit-index uniqueness.
    let v = handle_op(
        "learning_vector",
        &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY"},{"chunk_id":"c2","text":"LAW"}]}),
    )
    .unwrap();
    let idx: Vec<_> = v["jzloads"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|j| j["type"] == json!("HAS_CHUNK"))
        .map(|j| j["chunk_index"].clone())
        .collect();
    assert_eq!(idx, vec![json!(0), json!(1)]);
    has(
        &msg(
            "learning_vector",
            &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY","chunk_index":1},
        {"chunk_id":"c2","text":"LAW"}]}),
        ),
        "chunk_index",
        "duplicate",
    );
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY","chunk_index":0},
        {"chunk_id":"c2","text":"LAW"}]})
    )
    .is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text <=1000000 chars",
        "terms/chunk_id non-blank unpadded <=4096 no invisible/control",
        "chunk_index defaults to position and is unique",
        "max_tokens integer in [1, 1000000]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "tokenize",
        r#"{"op":"tokenize","input":{"text":"ENTITY","text":"ENTITY"}}"#,
    );
}
