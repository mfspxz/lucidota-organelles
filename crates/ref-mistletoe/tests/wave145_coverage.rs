//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_mistletoe::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mistletoe"))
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
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave145() {
    let g = json!({"nodes": ["a", "b", "c"],
        "adj": {"a": ["c"], "b": ["c"], "c": ["a", "b"]}});
    let o = handle_op("degree", &g).unwrap();
    assert_eq!(o["degree_centrality"], json!({"a": 1, "b": 1, "c": 2}));
    let o = handle_op("components", &g).unwrap();
    assert_eq!(o["connected_components"], json!([["a", "b", "c"]]));
    // Pinned: supplied edge_count passthrough preserved.
    let mut s = g.clone();
    s["edge_count"] = json!(7);
    let o = handle_op("scores", &s).unwrap();
    assert_eq!(o["edge_count"], json!(7));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "degree",
        &json!({"nodes": [], "adj": {}, "bogus\u{e0100}": 1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op("degree", &json!({"nodes": ["a\u{e0100}"], "adj": {}})).is_err());
    assert!(handle_op("degree", &json!({"nodes": ["a\u{3164}"], "adj": {}})).is_err());
    assert!(handle_op(
        "scores",
        &json!({"nodes": ["a"], "adj": {},
        "source": "s\u{2800}"})
    )
    .is_err());
    assert!(handle_op(
        "scores",
        &json!({"nodes": ["a"], "adj": {},
        "generated_at": "2026\u{e0100}"})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("degree", &json!({"adj": {}})), "nodes", "missing");
    has(
        &msg("degree", &json!({"nodes": null, "adj": {}})),
        "nodes",
        "null",
    );
    has(
        &msg("degree", &json!({"nodes": ["a", null], "adj": {}})),
        "nodes[1]",
        "null",
    );
    has(&msg("degree", &json!({"nodes": ["a"]})), "adj", "missing");
    has(
        &msg("degree", &json!({"nodes": ["a"], "adj": null})),
        "adj",
        "null",
    );
    has(
        &msg("degree", &json!({"nodes": ["a"], "adj": {"a": [null]}})),
        "adj.a[0]",
        "null",
    );
    has(
        &msg(
            "pagerank",
            &json!({"nodes": ["a"], "adj": {}, "damping": null}),
        ),
        "damping",
        "null",
    );
    has(
        &msg(
            "pagerank",
            &json!({"nodes": ["a"], "adj": {}, "iterations": "1"}),
        ),
        "iterations",
        "string",
    );
    has(
        &msg(
            "scores",
            &json!({"nodes": ["a"], "adj": {}, "edge_count": null}),
        ),
        "edge_count",
        "null",
    );
}
#[test]
fn non_object_and_core_canonical_ties() {
    shape_named("degree");
    // Degree/component ties depended on input node order.
    let o = handle_op(
        "scores",
        &json!({"nodes": ["b", "a", "c"],
        "adj": {"a": ["c"], "b": ["c"], "c": ["a", "b"]}}),
    )
    .unwrap();
    assert_eq!(o["top10_degree"][0]["node"], json!("c"));
    assert_eq!(o["top10_degree"][1]["node"], json!("a"));
    assert_eq!(o["top10_degree"][2]["node"], json!("b"));
    let o = handle_op(
        "components",
        &json!({"nodes": ["d", "c", "b", "a"], "adj": {}}),
    )
    .unwrap();
    assert_eq!(
        o["connected_components"],
        json!([["a"], ["b"], ["c"], ["d"]])
    );
    // edge_count beyond 2^53 silently rounded for JSON consumers.
    assert!(handle_op(
        "scores",
        &json!({"nodes": ["a"], "adj": {},
        "edge_count": 9007199254740993u64})
    )
    .is_err());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical unique nodes",
        "adj keys and neighbours are nodes",
        "unique adj neighbours",
        "canonical source identity",
        "canonical generated_at identity",
        "edge_count within 2^53",
        "10000000 pagerank work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("degree", "{\"nodes\":[],\"adj\":{}}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"degree","input":{"nodes":["a"],"adj":{"a":[],"a":[]}}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
