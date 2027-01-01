//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_batch_launcher::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-batch-launcher"))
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
fn valid_semantics_preserved_wave144() {
    let o = handle_op(
        "plan",
        &json!({"batches":[{"a":1},{"b":2}],"max_cloud_workers":1}),
    )
    .unwrap();
    assert_eq!(o["launch_count"], json!(2));
    assert_eq!(o["selected_workers"], json!(1));
    let o = handle_op("command", &json!({"batch":{"b":1,"a":2}})).unwrap();
    assert_eq!(o["cmd"][5], json!("{\"a\":2,\"b\":1}"));
    let o = handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/tmp/r.json\n","subreceipt":{"blockers":["x"]}}),
    )
    .unwrap();
    assert_eq!(o["report_path"], json!("/tmp/r.json"));
    assert_eq!(o["blockers"], json!(["x"]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("plan", &json!({"batches":[],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op("command", &json!({"batch":{},"python":"py\u{e0100}"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":"m\u{3164}"})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/tmp/\u{2800}r\n"})
    )
    .is_err());
    // Duplicate blockers are pinned preserved semantics (wave43).
    let o = handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/tmp/r\n","subreceipt":{"blockers":["x","x"]}}),
    )
    .unwrap();
    assert_eq!(o["blockers"], json!(["x", "x"]));
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("plan", &json!({})), "batches", "missing");
    has(&msg("plan", &json!({"batches":null})), "batches", "null");
    has(&msg("plan", &json!({"batches":"x"})), "batches", "string");
    has(
        &msg("plan", &json!({"batches":[null]})),
        "batches[0]",
        "null",
    );
    has(
        &msg("plan", &json!({"batches":[],"max_cloud_workers":null})),
        "max_cloud_workers",
        "null",
    );
    has(
        &msg("plan", &json!({"batches":[],"max_cloud_workers":"24"})),
        "max_cloud_workers",
        "string",
    );
    has(&msg("command", &json!({})), "batch", "missing");
    has(&msg("command", &json!({"batch":null})), "batch", "null");
    has(
        &msg("command", &json!({"batch":{},"execute":null})),
        "execute",
        "null",
    );
    has(&msg("parse_launch", &json!({})), "stdout", "missing");
    has(
        &msg("parse_launch", &json!({"stdout":null})),
        "stdout",
        "null",
    );
    has(
        &msg("parse_launch", &json!({"stdout":"x","stderr":null})),
        "stderr",
        "null",
    );
    has(
        &msg("parse_launch", &json!({"stdout":"x","returncode":"0"})),
        "returncode",
        "string",
    );
    has(
        &msg("parse_launch", &json!({"stdout":"x","elapsed_ms":"1"})),
        "elapsed_ms",
        "string",
    );
    has(
        &msg("parse_launch", &json!({"stdout":"x","batch_size":1.5})),
        "batch_size",
        "number",
    );
    has(
        &msg(
            "parse_launch",
            &json!({"stdout":"x","subreceipt":{"blockers":[null]}}),
        ),
        "blockers[0]",
        "null",
    );
}
#[test]
fn non_object_and_core_py_escape() {
    shape_named("plan");
    // Python json.dumps ensure_ascii uses short \b \f escapes; the port
    // emitted \u0008 \u000c, so --task bytes differed from the source.
    let o = handle_op("command", &json!({"batch":{"a":"\u{8}\u{c}"}})).unwrap();
    assert_eq!(o["cmd"][5], json!("{\"a\":\"\\b\\f\"}"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical python/model identity",
        "no leading '-'",
        "depth at most 100",
        "100000 nodes",
        "1000000 total chars",
        "canonical blockers",
        "within 2^53",
        "canonical report_path",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("plan", "{\"batches\":[]}");
    let (ok, _o, err) = run_bin(br#"{"op":"plan","input":{"batches":[],"batches":[]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
