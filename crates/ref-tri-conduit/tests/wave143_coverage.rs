//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_tri_conduit::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tri-conduit"))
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

#[test]
fn valid_semantics_preserved_wave143() {
    let o = handle_op(
        "signal_scores",
        &json!({"data_text":"hello","status_code":200,"mime":"text/html"}),
    )
    .unwrap();
    assert_eq!(o["size"], json!(5));
    let o = handle_op("decide", &json!({"observations":10,"data_len":100})).unwrap();
    assert!(o["action"].is_string());
}
#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let m = msg("signal_scores", &json!({"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("recovery", &json!({}));
    assert!(m.contains("max_bytes") && m.contains("missing"), "{m}");
    let m = msg("recovery", &json!({"max_bytes":null}));
    assert!(m.contains("max_bytes") && m.contains("null"), "{m}");
    let m = msg("recovery", &json!({"max_bytes":"1"}));
    assert!(m.contains("max_bytes") && m.contains("string"), "{m}");
    let m = msg("signal_scores", &json!({"data_bytes":[0,null]}));
    assert!(m.contains("data_bytes[1]") && m.contains("null"), "{m}");
    let m = msg("signal_scores", &json!({"data_bytes":[256]}));
    assert!(m.contains("data_bytes[0]"), "{m}");
    let m = msg("signal_scores", &json!({"status_code":null}));
    assert!(m.contains("status_code") && m.contains("null"), "{m}");
    let m = msg("recovery", &json!({"max_bytes":10,"parse_error":"x"}));
    assert!(m.contains("parse_error") && m.contains("string"), "{m}");
    let m = msg("decide", &json!({"observations":null}));
    assert!(m.contains("observations") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_mime_invisible() {
    shape_named("signal_scores");
    let m = msg("signal_scores", &json!({"mime":"text/html\u{e0100}"}));
    assert!(m.contains("mime"), "{m}");
    let m = msg(
        "decide",
        &json!({"observations":10,"standby_temperature":-1}),
    );
    assert!(
        m.contains("standby_temperature") && m.contains(">= 0"),
        "{m}"
    );
    let m = msg("signal_scores", &json!({"data_text":null}));
    assert!(m.contains("data_text") && m.contains("null"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "exactly one data source",
        "10000000 bytes",
        "canonical mime",
        "delta > 0 exclusive",
        "range_r > 0 exclusive",
        "within 2^53",
        "standby_temperature >= 0",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("signal_scores", "{\"data_len\":3}");
    let (ok, _o, err) = run_bin(br#"{"op":"signal_scores","input":{"data_len":3,"data_len":4}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
