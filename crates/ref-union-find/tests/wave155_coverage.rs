//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_union_find::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-union-find"))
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
    json!({"n":4,"pairs":[[0,1,2.0],[2,3,1.0]],"threshold":2})
}
#[test]
fn valid_semantics_preserved_wave155() {
    let v = handle_op("cluster", &valid()).unwrap();
    assert_eq!(v["clusters"], json!([[0, 1], [2], [3]]));
    assert_eq!(v["pairs_used"], json!(1));
    let v = handle_op("components", &json!({"n":4,"edges":[[2,3]]})).unwrap();
    assert_eq!(v["comp"], json!([1, 2, 0, 0]));
    // Direct self-pair semantics preserved (pinned wave26/55).
    assert_eq!(ref_union_find::cluster_pairs(2, &[(0, 0, 5.0)], 2.0).1, 1);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("cluster", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(
        &msg("cluster", &json!({"pairs":[],"threshold":1})),
        "n",
        "missing",
    );
    has(
        &msg("cluster", &json!({"n":null,"pairs":[],"threshold":1})),
        "n",
        "null",
    );
    has(
        &msg("cluster", &json!({"n":2,"threshold":1})),
        "pairs",
        "missing",
    );
    has(
        &msg("cluster", &json!({"n":2,"pairs":null,"threshold":1})),
        "pairs",
        "null",
    );
    has(
        &msg("cluster", &json!({"n":2,"pairs":[]})),
        "threshold",
        "missing",
    );
    has(
        &msg("cluster", &json!({"n":2,"pairs":[],"threshold":null})),
        "threshold",
        "null",
    );
    has(
        &msg("cluster", &json!({"n":2,"pairs":[],"threshold":"1"})),
        "threshold",
        "string",
    );
    has(
        &msg("cluster", &json!({"n":2,"pairs":[[0,1,"5"]],"threshold":1})),
        "pairs[0][2]",
        "string",
    );
    has(&msg("components", &json!({"n":2})), "edges", "missing");
    has(
        &msg("components", &json!({"n":2,"edges":null})),
        "edges",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[[0,"1"]]})),
        "edges[0][1]",
        "string",
    );
}
#[test]
fn non_object_and_core_duplicate_direct_pairs_used() {
    non_object("cluster");
    // Direct duplicate/reversed pairs double-counted pairs_used (handle
    // rejects duplicates; rank-fusion direct duplicates were fixed wave120).
    let (c, used) = ref_union_find::cluster_pairs(3, &[(0, 1, 5.0), (1, 0, 5.0), (0, 1, 1.0)], 2.0);
    assert_eq!((c, used), (vec![vec![0, 1], vec![2]], 1));
    let (_, used) = ref_union_find::cluster_pairs(2, &[(0, 0, 5.0), (0, 0, 5.0)], 2.0);
    assert_eq!(used, 1);
    // Unique passing pairs still count even when the merge is redundant.
    let (_, used) = ref_union_find::cluster_pairs(3, &[(0, 1, 5.0), (1, 2, 5.0), (0, 2, 5.0)], 2.0);
    assert_eq!(used, 3);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["duplicate", "invisible", "missing"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check("cluster",
        "{\"op\":\"cluster\",\"input\":{\"n\":2,\"pairs\":[],\"threshold\":1,\"\\u0074hreshold\":1}}");
}
