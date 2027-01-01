//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hits::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hits"))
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
    let o = handle_op("rank", &json!({"edges":[["a","b"],["b","a"]]})).unwrap();
    assert_eq!(o["converged"], json!(true));
    assert!((o["nodes"][0]["authority"].as_f64().unwrap() - 1.0 / 2f64.sqrt()).abs() < 1e-9);
    let o = handle_op(
        "step",
        &json!({"edges":[["a","d"],["b","d"]],"hub":{"a":1,"b":1}}),
    )
    .unwrap();
    assert!((o["authority"]["d"].as_f64().unwrap() - 1.0).abs() < 1e-12);
}
#[test]
fn extended_invisibles_identity_and_echo() {
    let m = msg("rank", &json!({"edges":[["a\u{e0100}","b"]]}));
    assert!(m.contains("edges[0]"), "{m}");
    let m = msg(
        "rank",
        &json!({"edges":[["a","b"]],"nodes":["a","b\u{3164}"]}),
    );
    assert!(m.contains("nodes[1]"), "{m}");
    let op = format!("x\u{e0100}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    let m = msg("rank", &json!({"edges":[["a","b"]],"bogus\u{e0100}":1}));
    assert!(
        m.contains("unknown field") && !m.contains('\u{e0100}'),
        "{m}"
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("rank", &json!({})).contains("missing"));
    let m = msg("rank", &json!({"edges":null}));
    assert!(m.contains("edges") && m.contains("null"), "{m}");
    let m = msg("rank", &json!({"edges":[["a",null]]}));
    assert!(m.contains("edges[0]") && m.contains("null"), "{m}");
    let m = msg("rank", &json!({"edges":[{"from":"a"}]}));
    assert!(m.contains("edges[0].to") && m.contains("missing"), "{m}");
    let m = msg("rank", &json!({"edges":[["a","b"]],"tol":null}));
    assert!(m.contains("tol") && m.contains("null"), "{m}");
    let m = msg("rank", &json!({"edges":[["a","b"]],"max_iter":"3"}));
    assert!(m.contains("max_iter") && m.contains("string"), "{m}");
    let m = msg("step", &json!({"edges":[["a","b"]]}));
    assert!(m.contains("hub") && m.contains("missing"), "{m}");
    let m = msg("step", &json!({"edges":[["a","b"]],"hub":{"a":"x"}}));
    assert!(m.contains("hub") && m.contains("string"), "{m}");
    let m = msg("rank", &json!({"edges":[["a","b"]],"nodes":["a",null]}));
    assert!(m.contains("nodes[1]") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("rank");
    let m = msg("rank", &json!({"edges":["ab"]}));
    assert!(m.contains("edges[0]") && m.contains("string"), "{m}");
    let m = msg("rank", &json!({"edges":[{"from":"a","to":"b","bogus":1}]}));
    assert!(m.contains("edges[0]") && m.contains("bogus"), "{m}");
    let m = msg("step", &json!({"edges":[["a","b"]],"hub":{"zzz":1}}));
    assert!(m.contains("zzz"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "tol in (0,1) exclusive",
        "canonical node ids",
        "integers within 2^53",
        "10000000 total node id text",
        "work cap max_iter*(edges+nodes)",
        "hub keys must be graph nodes",
        "duplicate edges deduplicated and counted",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let edges = &m["contracts"][0]["input_schema"]["properties"]["edges"];
    assert!(
        edges.get("items").is_some(),
        "edges items undeclared: {edges}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"rank\",\"\\u006fp\":\"rank\",\"input\":{\"edges\":[[\"a\",\"b\"]]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
