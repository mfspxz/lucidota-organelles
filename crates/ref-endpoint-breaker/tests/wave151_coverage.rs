//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_endpoint_breaker::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-endpoint-breaker"))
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
    json!({"success":false,"breaker":{"failure_threshold":3,"failures":1}})
}
#[test]
fn valid_semantics_preserved_wave151() {
    let v = handle_op("record", &valid()).unwrap();
    assert_eq!(v["failures"], json!(2));
    assert_eq!(v["open"], json!(false));
    assert_eq!(v["allow"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("record", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        assert!(
            handle_op("pool_available", &json!({"endpoints":[bad]})).is_err(),
            "{bad:?} endpoint accepted"
        );
        let mut v = valid();
        v["event_at"] = json!(bad);
        assert!(
            handle_op("record", &v).is_err(),
            "{bad:?} event_at accepted"
        );
        let mut v = valid();
        v["breaker"]["last_event_at"] = json!(bad);
        assert!(
            handle_op("record", &v).is_err(),
            "{bad:?} last_event_at accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("record", &json!({})), "success", "missing");
    has(&msg("record", &json!({"success":null})), "success", "null");
    let mut v = valid();
    v["breaker"] = json!(null);
    has(&msg("record", &v), "breaker", "null");
    let mut v = valid();
    v["breaker"]["failures"] = json!(null);
    has(&msg("record", &v), "failures", "null");
    let mut v = valid();
    v["failure_threshold"] = json!(null);
    has(&msg("record", &v), "failure_threshold", "null");
    let mut v = valid();
    v["event_at"] = json!(null);
    has(&msg("record", &v), "event_at", "null");
    has(&msg("pool_available", &json!({})), "endpoints", "missing");
    has(
        &msg("pool_available", &json!({"endpoints":null})),
        "endpoints",
        "null",
    );
    has(
        &msg("pool_available", &json!({"endpoints":[null]})),
        "endpoints[0]",
        "null",
    );
    has(&msg("select", &json!({"record":null})), "record", "null");
    has(
        &msg("select", &json!({"record":{"success":true}})),
        "record.engine_id",
        "missing",
    );
    has(
        &msg(
            "select",
            &json!({"record":{"engine_id":null,"success":true}}),
        ),
        "record.engine_id",
        "null",
    );
    has(
        &msg(
            "select",
            &json!({"record":{"engine_id":"cpu_fairyfuse_ternary"}}),
        ),
        "record.success",
        "missing",
    );
    has(
        &msg("plan", &json!({"generated_at":null})),
        "generated_at",
        "null",
    );
}
#[test]
fn non_object_and_core_contradictory_flags() {
    non_object("record");
    // require_vram + prefer_cpu silently let require_vram win.
    has(
        &msg("select", &json!({"require_vram":true,"prefer_cpu":true})),
        "prefer_cpu",
        "contradict",
    );
    assert!(handle_op("select", &json!({"require_vram":true})).is_ok());
    assert!(handle_op("select", &json!({"prefer_cpu":true})).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "failure_threshold integer >= 1",
        "endpoints unique non-blank unpadded <=4096 no invisible/control",
        "require_vram and prefer_cpu not both true",
        "allow equals !open",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "record",
        r#"{"op":"record","input":{"success":true,"success":true}}"#,
    );
}
