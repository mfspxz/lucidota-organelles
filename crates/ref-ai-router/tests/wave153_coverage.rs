//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ai_router::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ai-router"))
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
    json!({"model":"poolside/laguna-xs-2.1"})
}
#[test]
fn valid_semantics_preserved_wave153() {
    assert_eq!(
        handle_op("timeout", &valid()).unwrap()["timeout_ms"],
        json!(30000)
    );
    assert_eq!(
        handle_op("week_start", &json!({"ts_ms":0})).unwrap()["week_start_ms"],
        json!(-259200000)
    );
    assert_eq!(
        handle_op("tokens_of", &json!({"data":{"usage":{"total_tokens":10}}})).unwrap()["tokens"],
        json!(10)
    );
    assert_eq!(
        handle_op("order_models", &json!({"lane":"l","models":["a","b"]})).unwrap()["ordered"],
        json!(["a", "b"])
    );
    assert_eq!(
        handle_op("select_nvidia", &json!({"messages":[{"content":"hi"}]})).unwrap()["model"],
        json!("poolside/laguna-xs-2.1")
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("timeout", valid());
    has(
        &msg("order_models", &json!({"lane":"l\u{e0100}","models":["a"]})),
        "lane",
        "invisible",
    );
    has(
        &msg("order_models", &json!({"lane":"l","models":["a\u{3164}"]})),
        "models",
        "invisible",
    );
    has(
        &msg("efficiency", &json!({"lanes":[{"name":"a\u{e0100}"}]})),
        "name",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("timeout", &json!({})), "model", "missing");
    has(&msg("timeout", &json!({"model":null})), "model", "null");
    has(&msg("timeout", &json!({"model":7})), "model", "number");
    has(
        &msg("timeout", &json!({"model":"m","lane_timeout_ms":null})),
        "lane_timeout_ms",
        "null",
    );
    has(
        &msg("order_models", &json!({"models":["a"]})),
        "lane",
        "missing",
    );
    has(
        &msg("order_models", &json!({"lane":null,"models":["a"]})),
        "lane",
        "null",
    );
    has(
        &msg("order_models", &json!({"lane":"l"})),
        "models",
        "missing",
    );
    has(
        &msg("order_models", &json!({"lane":"l","models":null})),
        "models",
        "null",
    );
    has(
        &msg("order_models", &json!({"lane":"l","models":[null]})),
        "models[0]",
        "null",
    );
    has(&msg("efficiency", &json!({})), "lanes", "missing");
    has(&msg("efficiency", &json!({"lanes":null})), "lanes", "null");
    has(
        &msg("efficiency", &json!({"lanes":[null]})),
        "lanes[0]",
        "null",
    );
    has(
        &msg("efficiency", &json!({"lanes":[{}]})),
        "name",
        "missing",
    );
    has(
        &msg("efficiency", &json!({"lanes":[{"name":null}]})),
        "name",
        "null",
    );
    has(&msg("tokens_of", &json!({})), "data", "missing");
    has(&msg("tokens_of", &json!({"data":null})), "data", "null");
    has(&msg("tokens_of", &json!({"data":{}})), "usage", "missing");
    has(
        &msg("tokens_of", &json!({"data":{"usage":null}})),
        "usage",
        "null",
    );
    has(&msg("week_start", &json!({})), "ts_ms", "missing");
    has(&msg("week_start", &json!({"ts_ms":null})), "ts_ms", "null");
    has(&msg("classify_sig", &json!({})), "msg", "missing");
    has(&msg("classify_sig", &json!({"msg":null})), "msg", "null");
    has(&msg("pin", &json!({"lanes":["nim"]})), "model", "missing");
    has(&msg("pin", &json!({"model":"nim/x"})), "lanes", "missing");
    has(&msg("free_catalog", &json!({})), "payload", "missing");
    has(
        &msg("free_catalog", &json!({"payload":null})),
        "payload",
        "null",
    );
    has(
        &msg("free_catalog", &json!({"payload":{}})),
        "data",
        "missing",
    );
    has(&msg("pace", &json!({"now_ms":0})), "name", "missing");
    has(&msg("pace", &json!({"name":"kilo"})), "now_ms", "missing");
    has(
        &msg("pace", &json!({"name":"kilo","now_ms":null})),
        "now_ms",
        "null",
    );
}
#[test]
fn non_object_and_core_fractional_tokens() {
    non_object("timeout");
    // Fractional usage counts silently floored to integers.
    has(
        &msg("tokens_of", &json!({"data":{"usage":{"total_tokens":1.5}}})),
        "total_tokens",
        "integer",
    );
    has(
        &msg(
            "tokens_of",
            &json!({"data":{"usage":{"prompt_tokens":1.5,"completion_tokens":2}}}),
        ),
        "prompt_tokens",
        "integer",
    );
    assert_eq!(
        handle_op(
            "tokens_of",
            &json!({"data":{"usage":{"total_tokens":10.0}}})
        )
        .unwrap()["tokens"],
        json!(10)
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "models unique non-blank unpadded <=4096 no invisible/control",
        "max_tokens integer in [1, 1000000]",
        "usage tokens integer >= 0",
        "lane_timeout_ms integer in [1, 3600000]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "timeout",
        r#"{"op":"timeout","input":{"model":"m","model":"m"}}"#,
    );
}
