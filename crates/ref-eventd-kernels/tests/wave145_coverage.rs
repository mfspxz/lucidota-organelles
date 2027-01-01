//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_eventd_kernels::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-eventd-kernels"))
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
    let o = handle_op("debounce_sim", &json!({"events_ms": [0]})).unwrap();
    assert_eq!(o["fires_ms"], json!([11000]));
    let o = handle_op(
        "ignore_filter",
        &json!({"paths": ["a/target/b"], "ignore_dirs": ["target"]}),
    )
    .unwrap();
    assert_eq!(o["skip"], json!(true));
    // Pinned: whitespace pattern is a legitimate substring, padded
    // prev_hash trims, duplicate-blocker style quirks preserved.
    let o = handle_op("ledger_chunk", &json!({"data": "a b\nc\n", "pattern": " "})).unwrap();
    assert_eq!(o["fired"].as_array().unwrap().len(), 1);
    let o = handle_op("effective", &json!({})).unwrap();
    assert_eq!(o["every_secs"], json!(30));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("effective", &json!({"bogus\u{e0100}": 1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "ledger_chunk",
        &json!({"data": "x\n", "pattern": "p\u{e0100}"})
    )
    .is_err());
    assert!(handle_op("ledger_chunk", &json!({"data": "x\n", "path": "p\u{3164}"})).is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output": "hi", "emit_kind": "watch\u{2800}.fired"})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths": ["a\u{e0100}/b"], "ignore_dirs": []})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths": ["a/b"], "ignore_dirs": ["a\u{3164}"]})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("debounce_sim", &json!({})), "events_ms", "missing");
    has(
        &msg("debounce_sim", &json!({"events_ms": null})),
        "events_ms",
        "null",
    );
    has(
        &msg("debounce_sim", &json!({"events_ms": [0, null]})),
        "events_ms[1]",
        "null",
    );
    has(
        &msg(
            "debounce_sim",
            &json!({"events_ms": [], "debounce_secs": null}),
        ),
        "debounce_secs",
        "null",
    );
    has(&msg("ledger_chunk", &json!({})), "data", "missing");
    has(&msg("ledger_chunk", &json!({"data": null})), "data", "null");
    has(
        &msg("ledger_chunk", &json!({"data": "x\n", "offset": "1"})),
        "offset",
        "string",
    );
    has(&msg("interval_decision", &json!({})), "output", "missing");
    has(
        &msg("interval_decision", &json!({"output": "x", "code": null})),
        "code",
        "null",
    );
    has(
        &msg(
            "interval_decision",
            &json!({"output": "x", "fire_on_exit": [0, "x"]}),
        ),
        "fire_on_exit[1]",
        "string",
    );
    has(
        &msg(
            "ignore_filter",
            &json!({"paths": [null], "ignore_dirs": []}),
        ),
        "paths[0]",
        "null",
    );
    has(
        &msg("effective", &json!({"every_secs": true})),
        "every_secs",
        "boolean",
    );
}
#[test]
fn non_object_and_core_ignore_slash_and_exact_ints() {
    shape_named("effective");
    // An ignore entry with '/' can never match a path component: it
    // silently never ignored anything.
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths": ["a/b/c"], "ignore_dirs": ["a/b"]})
    )
    .is_err());
    // Integers beyond 2^53 silently rounded for JSON consumers.
    assert!(handle_op("debounce_sim", &json!({"events_ms": [9007199254740993u64]})).is_err());
    assert!(handle_op("effective", &json!({"debounce_secs": 9007199254740993u64})).is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output": "x", "code": 9007199254740993u64})
    )
    .is_err());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "debounce floored at 2",
        "canonical pattern/path identity",
        "unique fire_on_exit",
        "canonical emit_kind identity",
        "ignore_dirs entries contain no slash",
        "unique ignore_dirs",
        "every_secs floored at 30",
        "integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("effective", "{}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"debounce_sim","input":{"events_ms":[0],"events_ms":[1]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
