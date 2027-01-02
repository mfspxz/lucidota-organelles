//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_decision_hygiene::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-decision-hygiene"))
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
    json!({"text":"evidence plan pause ask boundary done"})
}
#[test]
fn valid_semantics_preserved_wave152() {
    let v = handle_op("counts", &valid()).unwrap();
    assert_eq!(v["score"], json!(7200));
    assert_eq!(v["label"], json!("high_decision_hygiene"));
    assert_eq!(
        handle_op("excerpt", &json!({"text":"a  b","n":3})).unwrap()["excerpt"],
        json!("a b")
    );
    let v = handle_op(
        "monthly",
        &json!({"rows":[
        {"occurred_at":"2026-01-01","score":10}]}),
    )
    .unwrap();
    assert_eq!(v["months"][0]["month"], json!("2026-01"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("counts", valid());
    for bad in ["\u{3164}", "\u{2800}"] {
        assert!(
            handle_op("counts", &json!({"text":format!("evi{bad}dence")})).is_err(),
            "{bad:?} text accepted"
        );
        assert!(
            handle_op("excerpt", &json!({"text":format!("a{bad}b")})).is_err(),
            "{bad:?} excerpt accepted"
        );
    }
    let m = msg("score", &json!({"counts":{"bogus\u{e0100}":1}}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("counts", &json!({})), "text", "missing");
    has(&msg("counts", &json!({"text":null})), "text", "null");
    has(&msg("score", &json!({})), "counts", "missing");
    has(&msg("score", &json!({"counts":null})), "counts", "null");
    has(
        &msg("score", &json!({"counts":{"evidence_count":null}})),
        "evidence_count",
        "null",
    );
    has(&msg("excerpt", &json!({"n":3})), "text", "missing");
    has(&msg("excerpt", &json!({"text":"x","n":null})), "n", "null");
    has(&msg("monthly", &json!({})), "rows", "missing");
    has(&msg("monthly", &json!({"rows":null})), "rows", "null");
    has(&msg("monthly", &json!({"rows":[null]})), "rows[0]", "null");
    has(
        &msg("monthly", &json!({"rows":[{"occurred_at":"2026-01-01"}]})),
        "score",
        "missing",
    );
    has(
        &msg(
            "monthly",
            &json!({"rows":[{"occurred_at":"2026-01-01","score":null}]}),
        ),
        "score",
        "null",
    );
    has(
        &msg(
            "monthly",
            &json!({"rows":[{"occurred_at":20260101,"score":1}]}),
        ),
        "occurred_at",
        "number",
    );
    has(
        &msg("compare_halves", &json!({"rows":null})),
        "rows",
        "null",
    );
}
#[test]
fn non_object_and_core_utc_offset_range() {
    non_object("counts");
    // Offsets up to +23:59 accepted; real UTC offsets are [-12:00,+14:00].
    for bad in [
        "2026-01-01T12:00:00+14:01",
        "2026-01-01T12:00:00+15:00",
        "2026-01-01T12:00:00-12:01",
        "2026-01-01T12:00:00-13:00",
    ] {
        assert!(
            handle_op(
                "compare_halves",
                &json!({"rows":[
            {"occurred_at":bad,"score":0},
            {"occurred_at":"2026-01-02T00:00:00Z","score":0}]})
            )
            .is_err(),
            "{bad} accepted"
        );
    }
    for good in ["2026-01-01T12:00:00+14:00", "2026-01-01T12:00:00-12:00"] {
        assert!(
            handle_op(
                "compare_halves",
                &json!({"rows":[
            {"occurred_at":good,"score":0},
            {"occurred_at":"2026-01-02T00:00:00Z","score":0}]})
            )
            .is_ok(),
            "{good} rejected"
        );
    }
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text <=1000000 chars no invisible format characters",
        "counts values integer in [0, 1000000000]",
        "occurred_at UTC offset in [-12:00, +14:00]",
        "n integer in [0, 100000]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "counts",
        r#"{"op":"counts","input":{"text":"evidence","text":"evidence"}}"#,
    );
}
