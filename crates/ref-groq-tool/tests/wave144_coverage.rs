//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_tool::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-tool"))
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
        "select",
        &json!({"route":"scout","active":["llama-3.3-70b-versatile"]}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    let o = handle_op("payload", &json!({"model":"m","system":"s","prompt":"p"})).unwrap();
    assert_eq!(o["max_tokens"], json!(2048));
    let o = handle_op("retry_sleep", &json!({"attempt":3,"retries":5})).unwrap();
    assert_eq!(o["sleep_secs"], json!(8));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "select",
        &json!({"route":"scout","active":[],"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("select", &json!({"route":"nope\u{e0100}","active":[]}));
    assert!(!m.contains('\u{e0100}') && m.contains("route"), "{m}");
    assert!(handle_op("select", &json!({"route":"scout","active":["a\u{3164}"]})).is_err());
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":[],"model_override":"m\u{2800}"})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"model":"m\u{e0100}","system":"s","prompt":"p"})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("select", &json!({"active":[]})), "route", "missing");
    has(
        &msg("select", &json!({"route":null,"active":[]})),
        "route",
        "null",
    );
    has(
        &msg("select", &json!({"route":"scout","active":null})),
        "active",
        "null",
    );
    has(
        &msg("select", &json!({"route":"scout","active":[null]})),
        "active[0]",
        "null",
    );
    has(
        &msg(
            "select",
            &json!({"route":"scout","active":[],"allow_preview":null}),
        ),
        "allow_preview",
        "null",
    );
    has(
        &msg(
            "select",
            &json!({"route":"scout","active":[],"model_override":null}),
        ),
        "model_override",
        "null",
    );
    has(
        &msg("payload", &json!({"system":"s","prompt":"p"})),
        "model",
        "missing",
    );
    has(
        &msg("payload", &json!({"model":"m","system":null,"prompt":"p"})),
        "system",
        "null",
    );
    has(
        &msg("payload", &json!({"model":"m","system":"s","prompt":1})),
        "prompt",
        "number",
    );
    has(
        &msg(
            "payload",
            &json!({"model":"m","system":"s","prompt":"p","max_tokens":"8"}),
        ),
        "max_tokens",
        "string",
    );
    has(
        &msg(
            "payload",
            &json!({"model":"m","system":"s","prompt":"p","temperature":"1"}),
        ),
        "temperature",
        "string",
    );
    has(
        &msg(
            "payload",
            &json!({"model":"m","system":"s","prompt":"p","json_mode":null}),
        ),
        "json_mode",
        "null",
    );
    has(&msg("retry_sleep", &json!({})), "attempt", "missing");
    has(
        &msg("retry_sleep", &json!({"attempt":null})),
        "attempt",
        "null",
    );
    has(
        &msg("retry_sleep", &json!({"attempt":1,"retries":null})),
        "retries",
        "null",
    );
}
#[test]
fn non_object_and_core_duplicate_active() {
    shape_named("select");
    // Duplicate active model ids were accepted (identity list).
    has(
        &msg("select", &json!({"route":"scout","active":["m","m"]})),
        "active",
        "unique",
    );
    // Truncated active listing used ASCII "..." with no marker discipline.
    let long = "x".repeat(100);
    let o = handle_op("select", &json!({"route":"fallback","active":[long]})).unwrap();
    assert!(o["error"].as_str().unwrap().contains('\u{2026}'), "{o}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical route/model identity",
        "unique active entries",
        "10000000 total active text",
        "attempt <= 63 when attempt < retries",
        "2^attempt u64 budget",
        "\"fallback\"",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("select", "{\"route\":\"scout\",\"active\":[]}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"select","input":{"route":"scout","route":"code","active":[]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
