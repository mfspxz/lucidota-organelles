//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pagerank::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pagerank"))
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
    json!({"n":3,"edges":[[0,1],[1,2],[2,0]]})
}
#[test]
fn valid_semantics_preserved_wave155() {
    let v = handle_op("pagerank", &valid()).unwrap();
    let s: f64 = v["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .sum();
    assert!((s - 1.0).abs() < 1e-6, "{s}");
    // Duplicate seeds accepted and deduped; self-loop ok (pinned wave120).
    assert!(handle_op("ppr", &json!({"n":2,"edges":[[0,0],[0,1]],"seeds":[0,0]})).is_ok());
    let r = ref_pagerank::pagerank_teleport(2, &[], &[1.0, 0.0], 0.0);
    assert_eq!(r.scores, vec![1.0, 0.0]);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("pagerank", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("pagerank", &json!({"edges":[]})), "n", "missing");
    has(&msg("pagerank", &json!({"n":null,"edges":[]})), "n", "null");
    has(
        &msg("pagerank", &json!({"n":"3","edges":[]})),
        "n",
        "string",
    );
    has(&msg("pagerank", &json!({"n":3})), "edges", "missing");
    has(
        &msg("pagerank", &json!({"n":3,"edges":null})),
        "edges",
        "null",
    );
    has(&msg("ppr", &json!({"n":2,"edges":[]})), "seeds", "missing");
    has(
        &msg("ppr", &json!({"n":2,"edges":[],"seeds":null})),
        "seeds",
        "null",
    );
    has(
        &msg("ppr", &json!({"n":2,"edges":[],"seeds":"0"})),
        "seeds",
        "string",
    );
    has(
        &msg("ppr", &json!({"n":2,"edges":[],"seeds":["0"]})),
        "seeds[0]",
        "string",
    );
    has(
        &msg("pagerank", &json!({"n":2,"edges":[[0,"1"]]})),
        "edges[0][1]",
        "string",
    );
}
#[test]
fn non_object_and_core_teleport_length_mismatch() {
    non_object("pagerank");
    // A teleport vector of the wrong length was silently truncated /
    // zero-padded, inventing a distribution the caller never declared;
    // malformed teleport falls back to uniform like empty/invalid does.
    let r = ref_pagerank::pagerank_teleport(2, &[], &[1.0], 0.0);
    assert_eq!(r.scores, vec![0.5, 0.5], "{:?}", r.scores);
    let r = ref_pagerank::pagerank_teleport(2, &[], &[1.0, 0.0, 0.0], 0.0);
    assert_eq!(r.scores, vec![0.5, 0.5], "{:?}", r.scores);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["teleport", "invisible", "missing"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "pagerank",
        "{\"op\":\"pagerank\",\"input\":{\"n\":2,\"\\u006e\":2,\"edges\":[]}}",
    );
}
