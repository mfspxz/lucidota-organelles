//! Wave147 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_krampus_stickers::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-stickers"))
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
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave147() {
    let v = handle_op("normalize", &json!({"text":"  a  b\tc "})).unwrap();
    assert_eq!(v["normalized"], json!("a b c"));
    assert_eq!(v["token_count"], json!(3));
    let v = handle_op("entropy", &json!({"text":"abcd"})).unwrap();
    assert!((v["entropy"].as_f64().unwrap() - 2.0).abs() < 1e-12, "{v}");
    let v = handle_op("sticker_score", &json!({"value":1,"full_scale":4})).unwrap();
    assert_eq!(v["score"], json!(2500));
    let v = handle_op("river_label", &json!({"features":{"goal_signal":1}})).unwrap();
    assert_eq!(v["label"], json!("goal_or_todo"));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("normalize", &json!({"text":"x","bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("river_label", &json!({"features":{"bogus\u{3164}":1}}));
    assert!(!m.contains('\u{3164}') && m.contains("bogus"), "{m}");
    for kind in [
        "code\u{e0100}",
        "code\u{3164}\u{2800}",
        "code\u{034f}",
        "code\u{fe0f}",
    ] {
        assert!(
            handle_op("river_label", &json!({"features":{},"component_kind":kind})).is_err(),
            "{kind:?}"
        );
    }
    let v = handle_op(
        "links",
        &json!({"text":"[a](https://example.com/\u{e0100}) [b](https://example.com/ok)"}),
    )
    .unwrap();
    assert_eq!(v["links"].as_array().unwrap().len(), 1, "{v}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("normalize", &json!({})), "text", "missing");
    has(&msg("normalize", &json!({"text":null})), "text", "null");
    has(&msg("normalize", &json!({"text":1})), "text", "number");
    has(
        &msg("sticker_score", &json!({"value":null,"full_scale":1})),
        "value",
        "null",
    );
    has(
        &msg("sticker_score", &json!({"value":1,"full_scale":"x"})),
        "full_scale",
        "string",
    );
    has(&msg("river_label", &json!({})), "features", "missing");
    has(
        &msg("river_label", &json!({"features":null})),
        "features",
        "null",
    );
    has(
        &msg("river_label", &json!({"features":[]})),
        "features",
        "array",
    );
    has(
        &msg("river_label", &json!({"features":{},"component_kind":null})),
        "component_kind",
        "null",
    );
    has(
        &msg("river_label", &json!({"features":{"goal_signal":null}})),
        "goal_signal",
        "null",
    );
    has(
        &msg("river_label", &json!({"features":{"goal_signal":"x"}})),
        "goal_signal",
        "string",
    );
}
#[test]
fn non_object_and_core_entropy_deterministic_and_url_canonical() {
    shape_named("normalize");
    // HashMap-order entropy sum varied in last bits between calls.
    let mut text = "a".repeat(5000);
    for i in 0..5000u32 {
        text.push(char::from_u32(0x4e00 + i).unwrap());
    }
    let first = handle_op("entropy", &json!({"text":text})).unwrap()["entropy"].clone();
    for _ in 0..200 {
        let v = handle_op("entropy", &json!({"text":text})).unwrap();
        assert_eq!(v["entropy"], first, "{v} vs {first}");
    }
    // Default port + host trailing dot are the same URL identity.
    let v = handle_op("links", &json!({"text":"https://EXAMPLE.com.:443/a https://example.com/a http://example.com:80/b http://example.com/b"})).unwrap();
    assert_eq!(v["links"].as_array().unwrap().len(), 2, "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "full_scale > 0 exclusive",
        "integers within 2^53",
        "canonical URL host",
        "entropy first 10000 chars deterministic",
        "component_kind default empty",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("normalize", "{\"text\":\"x\"}");
    let (ok, _o, err) = run_bin(br#"{"op":"normalize","input":{"text":"x","text":"y"}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
