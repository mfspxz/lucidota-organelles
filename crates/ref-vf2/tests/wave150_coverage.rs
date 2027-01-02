//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_vf2::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-vf2"))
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
    json!({"n":3,"edges":[[0,1],[1,2]],
        "pattern":{"nodes":[{},{}],"edges":[[0,1]]}})
}
#[test]
fn valid_semantics_preserved_wave150() {
    let v = handle_op("match", &valid()).unwrap();
    assert_eq!(v["count"], json!(4));
    assert_eq!(v["truncated"], json!(false));
    let mut input = valid();
    input["pattern"]["monotone"] = json!(true);
    let v = handle_op("match", &input).unwrap();
    assert_eq!(v["count"], json!(2));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("match", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let mut input = valid();
        input["node_ids"] = json!([bad, "b", "c"]);
        assert!(handle_op("match", &input).is_err(), "{bad:?} accepted");
        let mut input = valid();
        input["type_names"] = json!([bad]);
        assert!(handle_op("match", &input).is_err(), "{bad:?} accepted");
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("match", &json!({})), "n", "missing");
    let mut v = valid();
    v["n"] = json!(null);
    has(&msg("match", &v), "n", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("edges");
    has(&msg("match", &v), "edges", "missing");
    let mut v = valid();
    v["edges"] = json!([[0, null]]);
    has(&msg("match", &v), "edges[0][1]", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("pattern");
    has(&msg("match", &v), "pattern", "missing");
    let mut v = valid();
    v["pattern"] = json!(null);
    has(&msg("match", &v), "pattern", "null");
    let mut v = valid();
    v["pattern"] = json!({});
    has(&msg("match", &v), "pattern.nodes", "missing");
    let mut v = valid();
    v["pattern"]["nodes"] = json!(null);
    has(&msg("match", &v), "pattern.nodes", "null");
    let mut v = valid();
    v["pattern"]["nodes"] = json!([null]);
    has(&msg("match", &v), "pattern.nodes[0]", "null");
    let mut v = valid();
    v["pattern"]["nodes"] = json!([{"types":null}]);
    has(&msg("match", &v), "types", "null");
    let mut v = valid();
    v["pattern"]["nodes"] = json!([{"types":[null]}]);
    has(&msg("match", &v), "types[0]", "null");
    let mut v = valid();
    v["pattern"]["nodes"] = json!([{"min_degree":null}]);
    has(&msg("match", &v), "min_degree", "null");
    let mut v = valid();
    v["cap"] = json!(null);
    has(&msg("match", &v), "cap", "null");
    let mut v = valid();
    v["node_types"] = json!([null, 0, 0]);
    has(&msg("match", &v), "node_types[0]", "null");
    let mut v = valid();
    v["node_ids"] = json!([null, "b", "c"]);
    has(&msg("match", &v), "node_ids[0]", "null");
}
#[test]
fn non_object_and_core_empty_types() {
    non_object("match");
    // types: [] silently matched nothing (count 0, no error): an
    // empty allowlist is malformed, not a legitimate zero.
    let mut v = valid();
    v["pattern"]["nodes"] = json!([{"types":[]}, {}]);
    has(&msg("match", &v), "types", "non-empty");
    let mut v = valid();
    v["pattern"]["nodes"] = json!([{"types":[0]}, {}]);
    assert_eq!(handle_op("match", &v).unwrap()["count"], json!(4));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "n in [0, 100000]; edges capped 1000000 no self-loops",
        "pattern 1..=16 nodes; types non-empty unique u8 when present",
        "min_degree in [0, 100000]",
        "cap in [1, 1000000] default 100000; sample_cap in [0, 10000] default 10",
        "ids/names non-blank unpadded <=4096 no invisible/control",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "match",
        r#"{"op":"match","input":{"n":1,"n":1,"edges":[],"pattern":{"nodes":[{}]}}}"#,
    );
}
