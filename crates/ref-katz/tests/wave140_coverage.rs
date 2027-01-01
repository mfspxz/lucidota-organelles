//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_katz::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-katz"))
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
fn valid_semantics_preserved_wave140() {
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"alpha":0.1,"beta":1}),
    )
    .unwrap();
    assert_eq!(o["centrality"][0]["node"], json!("b"));
    assert!((o["centrality"][0]["katz"].as_f64().unwrap() - 1.1).abs() < 1e-9);
    let o = handle_op("spectral_radius", &json!({"edges":[{"from":"a","to":"b"}]})).unwrap();
    assert_eq!(o["spectral_radius"], json!(0.0));
}
#[test]
fn extended_invisibles_identity_rejected() {
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let m = msg("centrality", &json!({"edges":[{"from":bad,"to":"b"}]}));
        assert!(m.contains("edges[0].from"), "{m}");
    }
    let m = msg(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":["c\u{e0100}"]}),
    );
    assert!(m.contains("nodes[0]"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("centrality", &json!({})).contains("missing"));
    let m = msg("centrality", &json!({"edges":null}));
    assert!(m.contains("edges") && m.contains("null"), "{m}");
    let m = msg("centrality", &json!({"edges":[{"to":"b"}]}));
    assert!(m.contains("edges[0].from") && m.contains("missing"), "{m}");
    let m = msg(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b","weight":null}]}),
    );
    assert!(m.contains("edges[0].weight") && m.contains("null"), "{m}");
    let m = msg(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":[null]}),
    );
    assert!(m.contains("nodes[0]") && m.contains("null"), "{m}");
    let m = msg(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"alpha":"x"}),
    );
    assert!(m.contains("alpha") && m.contains("string"), "{m}");
    let m = msg("centrality", &json!({"edges":["x"]}));
    assert!(m.contains("edges[0]") && m.contains("string"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("centrality");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(
        s.contains("> 0") && s.contains("canonical") && s.contains("10000000"),
        "{s}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p="{\"op\":\"centrality\",\"\\u006fp\":\"centrality\",\"input\":{\"edges\":[{\"from\":\"a\",\"to\":\"b\"}]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
