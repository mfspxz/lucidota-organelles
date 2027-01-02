//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_kcore::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-kcore"))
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
    json!({"n":4,"edges":[[0,1],[1,2],[0,2]]})
}
#[test]
fn valid_semantics_preserved_wave155() {
    let v = handle_op("k_core", &valid()).unwrap();
    assert_eq!(v["core"], json!([2, 2, 2, 0]));
    assert_eq!(v["max_core"], json!(2));
    assert_eq!(v["hist"], json!([{"k":0,"count":1},{"k":2,"count":3}]));
    let v = handle_op("k_core", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["hist"], json!([]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("k_core", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("k_core", &json!({"edges":[]})), "n", "missing");
    has(&msg("k_core", &json!({"n":null,"edges":[]})), "n", "null");
    has(&msg("k_core", &json!({"n":"4","edges":[]})), "n", "string");
    has(&msg("k_core", &json!({"n":4.0,"edges":[]})), "n", "number");
    has(&msg("k_core", &json!({"n":4})), "edges", "missing");
    has(
        &msg("k_core", &json!({"n":4,"edges":null})),
        "edges",
        "null",
    );
    has(
        &msg("k_core", &json!({"n":4,"edges":{}})),
        "edges",
        "object",
    );
}
#[test]
fn non_object_and_core_edge_shape_distinct() {
    non_object("k_core");
    // Mistyped endpoints were reported as "edge out of range", masking
    // shape errors as range errors; row/endpoint shape is named now.
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0,"1"]]})),
        "edges[0][1]",
        "string",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0,null]]})),
        "edges[0][1]",
        "null",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0,1.0]]})),
        "edges[0][1]",
        "number",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":["01"]})),
        "edges[0]",
        "string",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0]]})),
        "edges[0]",
        "length",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0,2]]})),
        "edge",
        "range",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[1,1]]})),
        "self-loop",
        "rejected",
    );
    has(
        &msg("k_core", &json!({"n":2,"edges":[[0,1],[1,0]]})),
        "duplicate",
        "rejected",
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["edge", "invisible", "missing"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "k_core",
        "{\"op\":\"k_core\",\"input\":{\"n\":2,\"\\u006e\":2,\"edges\":[]}}",
    );
}
