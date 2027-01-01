//! Wave141 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_gauntlet::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-gauntlet"))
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

#[test]
fn valid_semantics_preserved_wave141() {
    let o = handle_op(
        "decision",
        &json!({"result":{"score":7,"gen":1,"name":"alpha","verdict":"ok"}}),
    )
    .unwrap();
    assert_eq!(o["survivor"], json!(true));
    assert_eq!(o["dst"], json!("gen1_alpha"));
    let o = handle_op("leaderboard", &json!({"results":[{"score":7},{"score":3}]})).unwrap();
    assert_eq!(o["survivors"], json!(1));
    assert_eq!(o["survival_rate"], json!("50.0%"));
    let o = handle_op(
        "parse_response",
        &json!({"content":"{\"score\":8,\"is_survivor\":true}"}),
    )
    .unwrap();
    assert_eq!(o["ok"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_generated_at() {
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    let m = msg(
        "leaderboard",
        &json!({"results":[],"generated_at":"2026\u{2800}"}),
    );
    assert!(m.contains("generated_at"), "{m}");
    let m = msg(
        "decision",
        &json!({"result":{"score":7,"gen":1,"name":"a\u{e0100}"}}),
    );
    assert!(m.contains("name"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("prompt", &json!({})).contains("missing"));
    let m = msg("prompt", &json!({"code":null}));
    assert!(m.contains("code") && m.contains("null"), "{m}");
    let m = msg("decision", &json!({}));
    assert!(m.contains("result") && m.contains("missing"), "{m}");
    let m = msg("decision", &json!({"result":{"gen":1,"name":"a"}}));
    assert!(m.contains("result.score") && m.contains("missing"), "{m}");
    let m = msg("decision", &json!({"result":{"score":"7"}}));
    assert!(m.contains("result.score") && m.contains("string"), "{m}");
    let m = msg(
        "decision",
        &json!({"result":{"score":7,"gen":"1","name":"a"}}),
    );
    assert!(m.contains("result.gen") && m.contains("string"), "{m}");
    let m = msg("leaderboard", &json!({"results":[{"score":7},null]}));
    assert!(m.contains("results[1]") && m.contains("null"), "{m}");
    let m = msg("leaderboard", &json!({"results":[{"verdict":"x"}]}));
    assert!(
        m.contains("results[0].score") && m.contains("missing"),
        "{m}"
    );
}
#[test]
fn non_object_nested_unknown_and_dup_content() {
    shape_named("prompt");
    let m = msg(
        "decision",
        &json!({"result":{"score":7,"gen":1,"name":"a","bogus":1}}),
    );
    assert!(m.contains("result") && m.contains("bogus"), "{m}");
    let m = msg("leaderboard", &json!({"results":[{"score":7,"bogus":1}]}));
    assert!(m.contains("results[0]") && m.contains("bogus"), "{m}");
    let o = handle_op(
        "parse_response",
        &json!({"content":"{\"score\":3,\"score\":9}"}),
    )
    .unwrap();
    assert_eq!(
        o["ok"],
        json!(false),
        "duplicate keys in content accepted: {o}"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "string or null",
        "unknown result fields rejected",
        "is_survivor must equal score>=6",
        "safe file stem",
        "canonical generated_at",
        "10000000 total results payload",
        "duplicate keys in content rejected",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let dec = &m["contracts"][2]["input_schema"]["properties"]["result"];
    assert_eq!(dec["additionalProperties"], json!(false), "{dec}");
    assert_eq!(
        dec["properties"]["verdict"]["type"],
        json!("string"),
        "{dec}"
    );
    assert!(
        dec["properties"]["verdict"]["description"]
            .as_str()
            .unwrap()
            .contains("string or null"),
        "{dec}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"prompt\",\"\\u006fp\":\"prompt\",\"input\":{\"code\":\"x\"}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
