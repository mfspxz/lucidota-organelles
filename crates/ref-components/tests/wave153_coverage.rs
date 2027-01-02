//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_components::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-components"))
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
    json!({"n":3,"edges":[[0,1]]})
}
#[test]
fn valid_semantics_preserved_wave153() {
    let v = handle_op("components", &valid()).unwrap();
    assert_eq!(v["sizes"], json!([2, 1]));
    assert_eq!(v["comp"], json!([0, 0, 1]));
    assert_eq!(v["n_singletons"], json!(1));
    let v = handle_op(
        "components",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,1],"type_names":["code","doc"]}),
    )
    .unwrap();
    assert_eq!(v["sizes"], json!([2]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("components", valid());
    has(
        &msg(
            "components",
            &json!({"n":2,"edges":[],"node_ids":["a\u{e0100}","b"]}),
        ),
        "node_ids",
        "invisible",
    );
    has(
        &msg(
            "components",
            &json!({"n":1,"edges":[],"type_names":["a\u{3164}"]}),
        ),
        "type_names",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("components", &json!({"edges":[]})), "n", "missing");
    has(
        &msg("components", &json!({"n":null,"edges":[]})),
        "n",
        "null",
    );
    has(
        &msg("components", &json!({"n":"3","edges":[]})),
        "n",
        "string",
    );
    has(&msg("components", &json!({"n":3})), "edges", "missing");
    has(
        &msg("components", &json!({"n":3,"edges":null})),
        "edges",
        "null",
    );
    has(
        &msg("components", &json!({"n":3,"edges":"x"})),
        "edges",
        "string",
    );
    has(
        &msg("components", &json!({"n":3,"edges":[[0,null]]})),
        "edges[0][1]",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"node_types":null})),
        "node_types",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"node_ids":null})),
        "node_ids",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"type_names":null})),
        "type_names",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"bridges":null})),
        "bridges",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"top_k":null})),
        "top_k",
        "null",
    );
    has(
        &msg("components", &json!({"n":2,"edges":[],"top_k":"5"})),
        "top_k",
        "string",
    );
}
#[test]
fn non_object_and_core_unnamed_node_types() {
    non_object("components");
    // Nonzero node_types without type_names silently merged into "?".
    has(
        &msg("components", &json!({"n":2,"edges":[],"node_types":[0,1]})),
        "type_names",
        "node_types",
    );
    assert!(handle_op("components", &json!({"n":2,"edges":[],"node_types":[0,0]})).is_ok());
    assert!(handle_op(
        "components",
        &json!({"n":2,"edges":[],"node_types":[0,1],
        "type_names":["code","doc"]})
    )
    .is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "n integer in [0, 1000000]",
        "edges [a,b] or [a,b,pred]",
        "node_types require type_names for nonzero types",
        "top_k integer in [0, 1000]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "components",
        r#"{"op":"components","input":{"n":3,"n":3,"edges":[[0,1]]}}"#,
    );
}
