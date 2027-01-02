//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_krampus_chrono::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-chrono"))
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

#[test]
fn valid_semantics_preserved_wave150() {
    let v = handle_op("parse", &json!({"raw":"2026-01-05"})).unwrap();
    assert_eq!(v["epoch"], json!(1767571200.0));
    assert_eq!(v["iso"], json!("2026-01-05T00:00:00Z"));
    let v = handle_op("parse", &json!({"raw":"Jan 5, 2026"})).unwrap();
    assert_eq!(v["epoch"], json!(1767571200.0));
    let v = handle_op("circadian", &json!({"timestamps":[0],"bins":48})).unwrap();
    assert_eq!(v["curve"].as_array().unwrap().len(), 48);
    let v = handle_op("candidates", &json!({"path":"x/2026-01-05.txt"})).unwrap();
    assert!(v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["source"] == json!("path_iso")));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("parse", json!({"raw":"2026-01-05"}));
    for bad in ["x\u{e0100}/2026-01-05", "x\u{3164}/2026-01-05", "x\u{2800}"] {
        assert!(
            handle_op("candidates", &json!({"path":bad})).is_err(),
            "{bad:?} accepted"
        );
    }
    let v = handle_op("parse", &json!({"raw":"2026-01-05\u{e0100}"})).unwrap();
    assert_eq!(v["epoch"], json!(null));
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("parse", &json!({})), "raw", "missing");
    has(&msg("parse", &json!({"raw":null})), "raw", "null");
    has(&msg("parse", &json!({"raw":1})), "raw", "number");
    has(&msg("candidates", &json!({})), "path", "missing");
    has(&msg("candidates", &json!({"path":null})), "path", "null");
    has(
        &msg("candidates", &json!({"path":"x","text":null})),
        "text",
        "null",
    );
    has(
        &msg("candidates", &json!({"path":"x","mtime":null})),
        "mtime",
        "null",
    );
    has(&msg("circadian", &json!({})), "timestamps", "missing");
    has(
        &msg("circadian", &json!({"timestamps":[0,null]})),
        "timestamps[1]",
        "null",
    );
    has(
        &msg("circadian", &json!({"timestamps":[0],"bins":null})),
        "bins",
        "null",
    );
    has(
        &msg("circadian", &json!({"timestamps":[0],"sigma":null})),
        "sigma",
        "null",
    );
    has(
        &msg("circadian_match", &json!({"a_times":[0]})),
        "b_times",
        "missing",
    );
    has(
        &msg("circadian_match", &json!({"a_times":[0],"b_times":null})),
        "b_times",
        "null",
    );
}
#[test]
fn non_object_and_core_month_forms() {
    non_object("parse");
    // Sept abbreviation and day-first month forms are ordinary dates
    // the extractor missed whole (parse null, no candidate).
    for (raw, iso) in [
        ("Sept 5, 2026", "2026-09-05T00:00:00Z"),
        ("Sept. 5th, 2026", "2026-09-05T00:00:00Z"),
        ("5 Jan 2026", "2026-01-05T00:00:00Z"),
        ("5th January 2026", "2026-01-05T00:00:00Z"),
    ] {
        let v = handle_op("parse", &json!({"raw":raw})).unwrap();
        assert_eq!(v["iso"], json!(iso), "{raw}");
    }
    for raw in ["5st Jan 2026", "31 Sept 2026"] {
        let v = handle_op("parse", &json!({"raw":raw})).unwrap();
        assert_eq!(v["epoch"], json!(null), "{raw}");
    }
    let v = handle_op(
        "candidates",
        &json!({"path":"x.txt","text":"written 5 Jan 2026 and Sept 6, 2026 by hand"}),
    )
    .unwrap();
    let isos: Vec<&str> = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["iso"].as_str())
        .collect();
    assert!(isos.contains(&"2026-01-05T00:00:00Z"), "{isos:?}");
    assert!(isos.contains(&"2026-09-06T00:00:00Z"), "{isos:?}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "raw capped 4096 bytes; years 1900..=2099",
        "month names incl Sept and day-first forms; ordinal suffix must agree",
        "offset magnitude <= 14:00",
        "path capped 4096 bytes no invisible/control; text capped 1000000 chars",
        "mtime birthtime epoch seconds in [0, 253402300800]",
        "by priority then earliest epoch",
        "timestamps capped 100000 finite integers within 2^53",
        "bins in [1, 100000] default 48; sigma in (0, 100] default 1.35",
        "a_times b_times non-empty capped 100000",
        "dead_quantile in [0, 1] default 0.3",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "parse",
        r#"{"op":"parse","input":{"raw":"2026-01-05","raw":"2026-01-06"}}"#,
    );
}
