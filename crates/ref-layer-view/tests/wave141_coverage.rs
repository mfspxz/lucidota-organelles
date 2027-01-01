//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_layer_view::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-layer-view"))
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
    let o = handle_op("canonical_id", &json!({"pairs":[["b","2"],["a","1"]]})).unwrap();
    assert_eq!(o["canonical"], json!("{\"a\":\"1\",\"b\":\"2\"}"));
    let o = handle_op("month_to_quarter", &json!({"month":"2026-05"})).unwrap();
    assert_eq!(o["quarter"], json!("2026-Q2"));
    let o = handle_op("derive_stats", &json!({"nodes":[{"id":"a","type":"document"},{"id":"b"}],"edges":[{"subject":"a","object":"b","predicate":"links"}]})).unwrap();
    assert_eq!(o["entity_nodes"], json!(1));
    assert_eq!(o["edges_total"], json!(1));
}
#[test]
fn extended_invisibles_identity_and_echo() {
    let m = msg("canonical_id", &json!({"pairs":[["a\u{e0100}","1"]]}));
    assert!(m.contains("pairs[0]"), "{m}");
    let m = msg(
        "derive_stats",
        &json!({"nodes":[{"id":"a\u{3164}"}],"edges":[]}),
    );
    assert!(m.contains("nodes[0].id"), "{m}");
    let m = msg(
        "derive_stats",
        &json!({"nodes":[],"edges":[{"subject":"a","object":"b","predicate":"p\u{2800}"}]}),
    );
    assert!(m.contains("edges[0].predicate"), "{m}");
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
    assert!(msg("canonical_id", &json!({})).contains("missing"));
    let m = msg("canonical_id", &json!({"pairs":null}));
    assert!(m.contains("pairs") && m.contains("null"), "{m}");
    let m = msg("canonical_id", &json!({"pairs":[["a",null]]}));
    assert!(m.contains("pairs[0][1]") && m.contains("null"), "{m}");
    let m = msg("month_to_quarter", &json!({"month":null}));
    assert!(m.contains("month") && m.contains("null"), "{m}");
    let m = msg("month_range", &json!({"min":"2026-01"}));
    assert!(m.contains("max") && m.contains("missing"), "{m}");
    let m = msg(
        "derive_stats",
        &json!({"nodes":[{"type":"document"}],"edges":[]}),
    );
    assert!(m.contains("nodes[0].id") && m.contains("missing"), "{m}");
    let m = msg(
        "derive_stats",
        &json!({"nodes":[],"edges":[{"subject":"a","object":"b"}]}),
    );
    assert!(
        m.contains("edges[0].predicate") && m.contains("missing"),
        "{m}"
    );
    let m = msg(
        "derive_stats",
        &json!({"nodes":[{"id":"a","type":1}],"edges":[]}),
    );
    assert!(m.contains("nodes[0].type") && m.contains("number"), "{m}");
}
#[test]
fn non_object_and_nested_unknown_named() {
    shape_named("canonical_id");
    // Extra node/edge fields pass through (pinned wave42 semantics).
    let o = handle_op("derive_stats", &json!({"nodes":[{"id":"a","label":" A "}],"edges":[{"subject":"a","object":"a","predicate":"p","weight":2}]})).unwrap();
    assert_eq!(o["edges_total"], json!(1));
    let m = msg("derive_stats", &json!({"nodes":["a"],"edges":[]}));
    assert!(m.contains("nodes[0]") && m.contains("string"), "{m}");
    let m = msg("derive_stats", &json!({"nodes":[],"edges":[null]}));
    assert!(m.contains("edges[0]") && m.contains("null"), "{m}");
    let m = msg("canonical_id", &json!({"pairs":["ab"]}));
    assert!(m.contains("pairs[0]") && m.contains("string"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "canonical pair keys",
        "unique pair keys",
        "1000000 total pair text",
        "YYYY-MM with month 01-12",
        "month_range span at most 12000",
        "canonical node ids",
        "string or null",
        "10000000 total identity text",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let nodes = &m["contracts"][3]["input_schema"]["properties"]["nodes"]["items"];
    assert!(
        nodes["description"]
            .as_str()
            .unwrap()
            .contains("pass through"),
        "{nodes}"
    );
    let edges = &m["contracts"][3]["input_schema"]["properties"]["edges"]["items"];
    assert!(
        edges["description"]
            .as_str()
            .unwrap()
            .contains("pass through"),
        "{edges}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"month_to_quarter\",\"\\u006fp\":\"month_to_quarter\",\"input\":{\"month\":\"2026-05\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
