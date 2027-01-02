//! Wave154 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_compute_router::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-compute-router"))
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
    json!({"extra":{"value":0.5}})
}
#[test]
fn valid_semantics_preserved_wave154() {
    assert_eq!(
        handle_op("task_value", &valid()).unwrap()["value"],
        json!(0.5)
    );
    let v = handle_op(
        "priority",
        &json!({"extra":{"priority":"P0","priority_minted_by":"governor"}}),
    )
    .unwrap();
    assert_eq!(v["priority"], json!("P0"));
    let v = handle_op(
        "priority",
        &json!({"extra":{"priority":"P0","priority_minted_by":"agent"}}),
    )
    .unwrap();
    assert_eq!(v["priority"], json!("P2"));
    let v = handle_op(
        "compat",
        &json!({"task_class":"inference","feasible":["nvidia/x","local/evil"]}),
    )
    .unwrap();
    assert_eq!(v["feasible"], json!(["nvidia/x"]));
    let v = handle_op("rank", &json!({"task":{"extra":{"value":0.9,"characterizes":["cell"],"characterizes_source":"local/agent"}},
        "feasible":[{"key":"local/agent"},{"key":"local/other"}]})).unwrap();
    assert_eq!(v["chosen_source"], json!("local/agent"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("task_value", valid());
    has(
        &msg(
            "compat",
            &json!({"task_class":"inference","feasible":["nvidia/x\u{3164}"]}),
        ),
        "feasible",
        "invisible",
    );
    has(
        &msg(
            "priority",
            &json!({"extra":{"value":0.5,"campaign":"c\u{2800}"}}),
        ),
        "invisible",
        "identit",
    );
    has(
        &msg(
            "compat",
            &json!({"task_class":"inference\u{e0100}","feasible":[]}),
        ),
        "invisible",
        "identit",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("task_value", &json!({})), "extra", "missing");
    has(&msg("task_value", &json!({"extra":null})), "extra", "null");
    has(&msg("task_value", &json!({"extra":[]})), "extra", "array");
    has(
        &msg("compat", &json!({"feasible":[]})),
        "task_class",
        "missing",
    );
    has(
        &msg("compat", &json!({"task_class":null,"feasible":[]})),
        "task_class",
        "null",
    );
    has(
        &msg("compat", &json!({"task_class":1,"feasible":[]})),
        "task_class",
        "number",
    );
    has(
        &msg("compat", &json!({"task_class":"inference"})),
        "feasible",
        "missing",
    );
    has(
        &msg("compat", &json!({"task_class":"inference","feasible":null})),
        "feasible",
        "null",
    );
    has(
        &msg("compat", &json!({"task_class":"inference","feasible":"x"})),
        "feasible",
        "string",
    );
    has(
        &msg("rank", &json!({"task":{},"feasible":[{}]})),
        "key",
        "missing",
    );
    has(
        &msg("rank", &json!({"task":{},"feasible":[{"key":null}]})),
        "key",
        "null",
    );
    has(
        &msg("rank", &json!({"task":{},"feasible":[{"key":1}]})),
        "key",
        "number",
    );
}
#[test]
fn non_object_and_core_characterizes_boundary() {
    non_object("task_value");
    // characterizes_source was a raw prefix: local/agent also matched
    // local/agent-evil, a different source entirely.
    let v = handle_op(
        "rank",
        &json!({"task":{"extra":{"value":0.9,"characterizes":["cell"],
        "characterizes_source":"local/agent"}},"feasible":[{"key":"local/agent-evil"}]}),
    )
    .unwrap();
    assert_eq!(v["chosen_source"], json!(null), "{v}");
    assert!(v["infeasible"].get("local/agent-evil").is_some(), "{v}");
    let v = handle_op(
        "rank",
        &json!({"task":{"extra":{"value":0.9,"characterizes":["cell"],
        "characterizes_source":"local/agent"}},"feasible":[{"key":"local/agent/x"}]}),
    )
    .unwrap();
    assert_eq!(v["chosen_source"], json!("local/agent/x"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&["characterizes_source", "boundary", "invisible"]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "task_value",
        "{\"op\":\"task_value\",\"input\":{\"extra\":{\"value\":0.5,\"\\u0076alue\":0.6}}}",
    );
}
