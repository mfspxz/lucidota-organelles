//! Wave147 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bridges::{build_adj, handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bridges"))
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
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave147() {
    let v = handle_op("bridges", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["n_bridges"], json!(2), "{v}");
    let v = handle_op("bridges", &json!({"n":3,"edges":[[0,1],[1,2],[2,0]]})).unwrap();
    assert_eq!(v["n_bridges"], json!(0), "{v}");
    let v = handle_op("holdout", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(
        v["n_train"].as_u64().unwrap() + v["n_held"].as_u64().unwrap(),
        2,
        "{v}"
    );
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("bridges", &json!({"n":1,"edges":[],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for bad in ["a\u{e0100}", "a\u{3164}\u{2800}", "a\u{034f}", "a\u{fe0f}"] {
        assert!(
            handle_op(
                "bridges",
                &json!({"n":2,"edges":[[0,1]],"node_ids":[bad,"b"]})
            )
            .is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op(
                "bridges",
                &json!({"n":2,"edges":[[0,1]],"type_names":[bad]})
            )
            .is_err(),
            "{bad:?}"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bridges", &json!({"edges":[]})), "n", "missing");
    has(&msg("bridges", &json!({"n":null,"edges":[]})), "n", "null");
    has(&msg("bridges", &json!({"n":"x","edges":[]})), "n", "string");
    has(&msg("bridges", &json!({"n":1})), "edges", "missing");
    has(
        &msg("bridges", &json!({"n":2,"edges":[[0,null]]})),
        "edges[0][1]",
        "null",
    );
    has(
        &msg("bridges", &json!({"n":2,"edges":[[0,1,"x"]]})),
        "edges[0][2]",
        "string",
    );
    has(
        &msg("holdout", &json!({"n":1,"edges":[],"seed":null})),
        "seed",
        "null",
    );
    has(
        &msg("holdout", &json!({"n":1,"edges":[],"seed":1.5})),
        "seed",
        "number",
    );
    has(
        &msg("bridges", &json!({"n":2,"edges":[],"node_types":[0,null]})),
        "node_types[1]",
        "null",
    );
    has(
        &msg("bridges", &json!({"n":2,"edges":[],"node_ids":["a",null]})),
        "node_ids[1]",
        "null",
    );
    has(
        &msg("bridges", &json!({"n":1,"edges":[],"type_names":[null]})),
        "type_names[0]",
        "null",
    );
}
#[test]
fn non_object_and_core_build_adj_huge_n() {
    shape_named("bridges");
    // build_adj allocated for all n: usize::MAX panicked (capacity
    // overflow) although adjacency depends only on pair endpoints.
    assert!(build_adj(usize::MAX, &[]).is_empty());
    assert_eq!(build_adj(usize::MAX, &[(0, 1, 0)]), vec![vec![1], vec![0]]);
    assert_eq!(build_adj(5, &[(0, 1, 0)]).len(), 5);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "seed default holdout",
        "holdout frac 0.10",
        "canonical unique node_ids identity",
        "edges capped at 1000000",
        "deterministic stratified holdout",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("bridges", "{\"n\":1,\"edges\":[]}");
    let (ok, _o, err) = run_bin(br#"{"op":"bridges","input":{"n":1,"n":2,"edges":[]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
