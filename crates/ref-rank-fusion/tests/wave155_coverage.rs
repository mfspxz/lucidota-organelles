//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_rank_fusion::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rank-fusion"))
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
    json!({"lists":[["x","y"],["y","z"]]})
}
#[test]
fn valid_semantics_preserved_wave155() {
    let v = handle_op("rrf", &valid()).unwrap();
    assert_eq!(v["fused"][0]["id"], json!("y"));
    let v = handle_op(
        "dedup",
        &json!({"ranking":["a1","b1","a2"],
        "groups":{"a1":"a","a2":"a","b1":"b"}}),
    )
    .unwrap();
    assert_eq!(v["ranking"], json!(["a1", "b1"]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("rrf", valid());
    has(
        &msg("rrf", &json!({"lists":[["x\u{e0100}"]]})),
        "invisible",
        "string",
    );
    has(
        &msg("dedup", &json!({"ranking":["a\u{3164}"],"groups":{}})),
        "invisible",
        "string",
    );
    has(
        &msg(
            "dedup",
            &json!({"ranking":["a"],"groups":{"a":"g\u{2800}"}}),
        ),
        "groups",
        "invisible",
    );
    has(
        &msg(
            "dedup",
            &json!({"ranking":["a"],"groups":{"a\u{e0100}":"g"}}),
        ),
        "groups",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("rrf", &json!({})), "lists", "missing");
    has(&msg("rrf", &json!({"lists":null})), "lists", "null");
    has(&msg("rrf", &json!({"lists":{}})), "lists", "object");
    has(&msg("rrf", &json!({"lists":[],"k":null})), "k", "null");
    has(&msg("rrf", &json!({"lists":[],"k":"60"})), "k", "string");
    has(
        &msg("rrf", &json!({"lists":[[1]]})),
        "lists[0][0]",
        "number",
    );
    has(&msg("dedup", &json!({"groups":{}})), "ranking", "missing");
    has(
        &msg("dedup", &json!({"ranking":null,"groups":{}})),
        "ranking",
        "null",
    );
    has(&msg("dedup", &json!({"ranking":[]})), "groups", "missing");
    has(
        &msg("dedup", &json!({"ranking":[],"groups":null})),
        "groups",
        "null",
    );
    has(
        &msg("dedup", &json!({"ranking":[],"groups":[]})),
        "groups",
        "array",
    );
    has(
        &msg("dedup", &json!({"ranking":["a"],"groups":{"a":1}})),
        "groups",
        "number",
    );
}
#[test]
fn non_object_and_core_group_namespace_and_k_cap() {
    non_object("rrf");
    // A group label collided with an ungrouped id of the same name:
    // a->group "b" silently evicted the ungrouped b from the ranking.
    let v = handle_op("dedup", &json!({"ranking":["a","b"],"groups":{"a":"b"}})).unwrap();
    assert_eq!(v["ranking"], json!(["a", "b"]));
    let v = handle_op("dedup", &json!({"ranking":["g","a"],"groups":{"a":"g"}})).unwrap();
    assert_eq!(v["ranking"], json!(["g", "a"]));
    let v = handle_op(
        "dedup",
        &json!({"ranking":["a","b"],"groups":{"a":"g","b":"g"}}),
    )
    .unwrap();
    assert_eq!(v["ranking"], json!(["a"]));
    // Float k beyond the schema maximum 2^53 was accepted (only integer
    // k was magnitude-checked); scores collapse to indistinguishable.
    has(
        &msg("rrf", &json!({"lists":[["x"]],"k":1e16})),
        "k",
        "9007199254740992",
    );
    assert!(handle_op("rrf", &json!({"lists":[["x"]],"k":9007199254740992.0})).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["group", "namespace", "invisible", "missing"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "rrf",
        "{\"op\":\"rrf\",\"input\":{\"lists\":[],\"\\u006cists\":[]}}",
    );
}
