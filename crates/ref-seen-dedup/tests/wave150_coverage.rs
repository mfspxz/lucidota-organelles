//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_seen_dedup::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-seen-dedup"))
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
    assert_eq!(
        handle_op(
            "normalize_url",
            &json!({"url":"HTTPS://Example.COM:443/a/b?utm_source=x&b=2&a=1#frag"})
        )
        .unwrap()["url"],
        json!("https://example.com/a/b?a=1&b=2")
    );
    let v = handle_op("check", &json!({"seen":[],"ids":["x","x"]})).unwrap();
    assert_eq!(v["len"], json!(1));
    assert_eq!(v["results"][0]["new"], json!(true));
    assert_eq!(v["results"][1]["new"], json!(false));
    let id = "a".repeat(64);
    let v = handle_op("load", &json!({"text":format!("{id}\n")})).unwrap();
    assert_eq!(v["len"], json!(1));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("normalize_url", json!({"url":"https://example.com/"}));
    assert!(handle_op(
        "triple_id",
        &json!({"subject":"a\u{e0100}b","verb":"v","object":"o"})
    )
    .is_err());
    assert!(handle_op("check", &json!({"ids":["a\u{3164}b"]})).is_err());
    assert!(handle_op(
        "normalize_url",
        &json!({"url":"https://example.com/\u{e0100}"})
    )
    .is_err());
    assert!(handle_op(
        "normalize_url",
        &json!({"url":"https://example.com/\u{2800}"})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("normalize_url", &json!({})), "url", "missing");
    has(&msg("normalize_url", &json!({"url":null})), "url", "null");
    has(&msg("normalize_url", &json!({"url":1})), "url", "number");
    has(
        &msg("item_id", &json!({"title":"t","url":"https://e.com/"})),
        "summary",
        "missing",
    );
    has(
        &msg(
            "triple_id",
            &json!({"subject":"s","verb":"v","object":"o","valid_from":null}),
        ),
        "valid_from",
        "null",
    );
    has(&msg("load", &json!({"text":null})), "text", "null");
    has(
        &msg("load", &json!({"text":"","mode":null})),
        "mode",
        "null",
    );
    has(&msg("check", &json!({})), "ids", "missing");
    has(&msg("check", &json!({"ids":[null]})), "ids[0]", "null");
    has(
        &msg("check", &json!({"ids":[],"seen":null})),
        "seen",
        "null",
    );
}
#[test]
fn non_object_and_core_url_canonical_gaps() {
    non_object("normalize_url");
    // Empty host was canonicalized to a malformed https:/// form;
    // unparseable input is pinned returned trimmed.
    assert_eq!(
        handle_op("normalize_url", &json!({"url":"http://:80/x"})).unwrap()["url"],
        json!("http://:80/x")
    );
    assert_eq!(
        handle_op("normalize_url", &json!({"url":"http://user@:80/x"})).unwrap()["url"],
        json!("http://user@:80/x")
    );
    // Percent-encoded dot segments and tracking names evaded the
    // url-crate canonical form, splitting one item into two ids.
    assert_eq!(
        handle_op(
            "normalize_url",
            &json!({"url":"https://EXAMPLE.com/a/%2e%2e/b?utm_%73ource=x&b=1"})
        )
        .unwrap()["url"],
        json!("https://example.com/b?b=1")
    );
    assert_eq!(
        handle_op(
            "normalize_url",
            &json!({"url":"https://example.com/a/%2E/b"})
        )
        .unwrap()["url"],
        json!("https://example.com/a/b")
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "title url summary capped 1000000 chars",
        "url no spaces or invisible/control characters",
        "tracking params incl percent-encoded names dropped",
        "percent-encoded dot segments resolve; empty host unparseable returned trimmed",
        "subject verb object non-blank unpadded <=4096 no invisible/control",
        "valid_from default 0 valid_to default i64::MAX",
        "text capped 10000000 chars 100000 lines; mode krx or triple default krx",
        "seen ids capped 100000 entries 1000000 identity chars total",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "normalize_url",
        r#"{"op":"normalize_url","input":{"url":"https://e.com/","url":"https://e.com/"}}"#,
    );
}
