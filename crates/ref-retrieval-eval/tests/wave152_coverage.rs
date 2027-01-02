//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_retrieval_eval::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-retrieval-eval"))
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
    json!({"ids":["a","b"],"vectors":[[1.0,0.0],[0.0,1.0]],"query_id":"a","keep":2})
}
#[test]
fn valid_semantics_preserved_wave152() {
    let v = handle_op("self_retrieval", &valid()).unwrap();
    assert_eq!(v["top"][0]["id"], json!("a"));
    assert_eq!(v["tie_size"], json!(1));
    let v = handle_op(
        "eval",
        &json!({"queries":[
        {"chunk_id":"a","answer_ids":["a"],"vector_raw":["a","b"]}]}),
    )
    .unwrap();
    assert_eq!(v["n_queries"], json!(1));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("self_retrieval", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let mut v = valid();
        v["ids"] = json!([bad, "b"]);
        assert!(
            handle_op("self_retrieval", &v).is_err(),
            "{bad:?} id accepted"
        );
        let mut v = valid();
        v["model"] = json!(bad);
        assert!(
            handle_op("self_retrieval", &v).is_err(),
            "{bad:?} model accepted"
        );
        assert!(
            handle_op(
                "eval",
                &json!({"queries":[
            {"chunk_id":bad,"answer_ids":["a"]}]})
            )
            .is_err(),
            "{bad:?} chunk accepted"
        );
        assert!(
            handle_op(
                "eval",
                &json!({"groups":{bad:"g"},"queries":[
            {"chunk_id":"a","answer_ids":["a"]}]})
            )
            .is_err(),
            "{bad:?} group accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(
        &msg(
            "self_retrieval",
            &json!({"vectors":[[1.0]],"query_index":0}),
        ),
        "ids",
        "missing",
    );
    let mut v = valid();
    v["ids"] = json!(null);
    has(&msg("self_retrieval", &v), "ids", "null");
    let mut v = valid();
    v["ids"] = json!([null, "b"]);
    has(&msg("self_retrieval", &v), "ids[0]", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("vectors");
    has(&msg("self_retrieval", &v), "vectors", "missing");
    let mut v = valid();
    v["vectors"] = json!(null);
    has(&msg("self_retrieval", &v), "vectors", "null");
    let mut v = valid();
    v["vectors"] = json!([null, [0.0, 1.0]]);
    has(&msg("self_retrieval", &v), "vectors[0]", "null");
    let mut v = valid();
    v["vectors"] = json!([[null, 0.0], [0.0, 1.0]]);
    has(&msg("self_retrieval", &v), "vectors[0][0]", "null");
    let mut v = valid();
    v["keep"] = json!(null);
    has(&msg("self_retrieval", &v), "keep", "null");
    let mut v = valid();
    v["model"] = json!(null);
    has(&msg("self_retrieval", &v), "model", "null");
    let mut v = valid();
    v["query_id"] = json!(null);
    has(&msg("self_retrieval", &v), "query_id", "null");
    has(&msg("eval", &json!({})), "queries", "missing");
    has(&msg("eval", &json!({"queries":null})), "queries", "null");
    has(
        &msg("eval", &json!({"queries":[null]})),
        "queries[0]",
        "null",
    );
    has(
        &msg("eval", &json!({"queries":[{"answer_ids":["a"]}]})),
        "chunk_id",
        "missing",
    );
    has(
        &msg(
            "eval",
            &json!({"queries":[{"chunk_id":null,"answer_ids":["a"]}]}),
        ),
        "chunk_id",
        "null",
    );
    has(
        &msg("eval", &json!({"queries":[{"chunk_id":"a"}]})),
        "answer_ids",
        "missing",
    );
    has(
        &msg(
            "eval",
            &json!({"queries":[{"chunk_id":"a","answer_ids":null}]}),
        ),
        "answer_ids",
        "null",
    );
    has(
        &msg(
            "eval",
            &json!({"queries":[{"chunk_id":"a","answer_ids":[null]}]}),
        ),
        "answer_ids[0]",
        "null",
    );
    has(
        &msg(
            "eval",
            &json!({"queries":[
        {"chunk_id":"a","answer_ids":["a"],"fts_phrase":null}]}),
        ),
        "fts_phrase",
        "null",
    );
    has(
        &msg(
            "eval",
            &json!({"groups":null,"queries":[
        {"chunk_id":"a","answer_ids":["a"]}]}),
        ),
        "groups",
        "null",
    );
    has(
        &msg(
            "eval",
            &json!({"groups":{"a":null},"queries":[
        {"chunk_id":"a","answer_ids":["a"]}]}),
        ),
        "groups.a",
        "null",
    );
    has(
        &msg(
            "eval",
            &json!({"name":null,"queries":[
        {"chunk_id":"a","answer_ids":["a"]}]}),
        ),
        "name",
        "null",
    );
}
#[test]
fn non_object_and_core_duplicate_query_id() {
    non_object("self_retrieval");
    // Duplicate query_id silently double-counted one query in summary.
    has(
        &msg(
            "eval",
            &json!({"queries":[
        {"chunk_id":"a","answer_ids":["a"],"query_id":"q1"},
        {"chunk_id":"b","answer_ids":["b"],"query_id":"q1"}]}),
        ),
        "query_id",
        "duplicate",
    );
    has(
        &msg(
            "eval",
            &json!({"queries":[
        {"chunk_id":"a","answer_ids":["a"]},
        {"chunk_id":"a","answer_ids":["a"]}]}),
        ),
        "query_id",
        "duplicate",
    );
    assert!(handle_op(
        "eval",
        &json!({"queries":[
        {"chunk_id":"a","answer_ids":["a"],"query_id":"q1"},
        {"chunk_id":"b","answer_ids":["b"],"query_id":"q2"}]})
    )
    .is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "ids non-blank unpadded <=4096 no invisible/control",
        "keep integer in [1, 100000]",
        "query_id unique per eval",
        "answer_ids non-empty per query",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "self_retrieval",
        r#"{"op":"self_retrieval","input":{"ids":["a"],"ids":["a"],"vectors":[[1.0]],"query_index":0}}"#,
    );
}
