//! Wave154 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_rete_gate::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rete-gate"))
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
    json!({"packet":{"text_surface":"evidence claim"}})
}
#[test]
fn valid_semantics_preserved_wave154() {
    let v = handle_op("prune", &valid()).unwrap();
    assert!(
        v["pool"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "gliner_zero_shot"),
        "{v}"
    );
    assert_eq!(v["terms"], json!(["CLAIM", "EVIDENCE"]));
    let v = handle_op(
        "reward",
        &json!({"packet":{},"result":{"fact_markers":2},
        "runtime_ms":0,"algorithm":"minhash"}),
    )
    .unwrap();
    assert_eq!(v["reward"], json!(1.995));
    let v = handle_op("stable_hash", &json!({"obj":{"b":1,"a":2}})).unwrap();
    assert_eq!(v["canonical"], json!("{\"a\":2,\"b\":1}"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("prune", valid());
    has(
        &msg("prune", &json!({"packet":{"source_path":"a\u{e0100}.pdf"}})),
        "source_path",
        "invisible",
    );
    has(
        &msg(
            "prune",
            &json!({"packet":{"ontology_terms":["EVENT\u{3164}"]}}),
        ),
        "ontology_terms",
        "invisible",
    );
    has(
        &msg(
            "prune",
            &json!({"packet":{},"existing_paths":["x\u{2800}"]}),
        ),
        "existing_paths",
        "invisible",
    );
    let m = msg(
        "execute",
        &json!({"algorithm":"minhash\u{e0100}","packet":{}}),
    );
    assert!(!m.contains('\u{e0100}'), "leaked {m:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("prune", &json!({})), "packet", "missing");
    has(&msg("prune", &json!({"packet":null})), "packet", "null");
    has(&msg("prune", &json!({"packet":[]})), "packet", "object");
    has(
        &msg("plan", &json!({"selected_algorithm":"minhash","packet":{}})),
        "pool",
        "missing",
    );
    has(
        &msg(
            "plan",
            &json!({"pool":null,"selected_algorithm":"minhash","packet":{}}),
        ),
        "pool",
        "null",
    );
    has(
        &msg(
            "plan",
            &json!({"pool":"minhash","selected_algorithm":"minhash","packet":{}}),
        ),
        "pool",
        "string",
    );
    has(
        &msg("plan", &json!({"pool":["minhash"],"packet":{}})),
        "selected_algorithm",
        "missing",
    );
    has(
        &msg(
            "plan",
            &json!({"pool":["minhash"],"selected_algorithm":null,"packet":{}}),
        ),
        "selected_algorithm",
        "null",
    );
    has(
        &msg(
            "reward",
            &json!({"packet":{},"result":{},"algorithm":"minhash"}),
        ),
        "runtime_ms",
        "missing",
    );
    has(
        &msg(
            "reward",
            &json!({"packet":{},"result":{},"runtime_ms":null,"algorithm":"minhash"}),
        ),
        "runtime_ms",
        "null",
    );
    has(
        &msg(
            "reward",
            &json!({"packet":{},"result":{},"runtime_ms":"x","algorithm":"minhash"}),
        ),
        "runtime_ms",
        "string",
    );
}
#[test]
fn non_object_and_core_ontology_whole_token() {
    non_object("prune");
    // Substring matching invented EVENT/TIME/CLAIM from EVENTUAL/TIMEOUT/CLAIMS.
    let v = handle_op(
        "prune",
        &json!({"packet":{"text_surface":"EVENTUAL TIMEOUT CLAIMS"}}),
    )
    .unwrap();
    assert_eq!(v["terms"], json!(["COMMENT", "SIGNAL"]), "{v}");
    let v = handle_op("prune", &json!({"packet":{"text_surface":"EVENT, claim!"}})).unwrap();
    assert_eq!(v["terms"], json!(["CLAIM", "EVENT"]));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["whole-token", "invisible", "ontology"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "prune",
        "{\"op\":\"prune\",\"input\":{\"packet\":{},\"\\u0070acket\":{}}}",
    );
}
