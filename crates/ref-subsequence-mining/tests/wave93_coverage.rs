use ref_subsequence_mining::{handle_op, manifest, mine};
use serde_json::json;

fn seqs() -> Vec<Vec<String>> {
    vec![
        vec!["a".into(), "b".into(), "c".into(), "a".into(), "b".into()],
        vec!["x".into(), "a".into(), "b".into(), "c".into()],
        vec!["a".into(), "b".into(), "d".into()],
    ]
}

#[test]
fn valid_semantics_preserved() {
    let o = mine(&seqs(), 2, 3).unwrap();
    let p = o["patterns"].as_array().unwrap();
    let ab = p
        .iter()
        .find(|r| r["pattern"] == json!(["a", "b"]))
        .unwrap();
    assert_eq!(ab["support"], 3);
    assert_eq!(ab["occurrences"], 4);
    assert_eq!(ab["maximal"], true);
    // Absent max_len keeps the default of 4.
    let o2 = handle_op(
        "mine",
        &json!({"sequences": [["a","b"],["a","b"]], "min_support": 2}),
    )
    .unwrap();
    assert_eq!(o2["sequences"], 2);
}

#[test]
fn unknown_op_and_field_echoes_bounded() {
    let huge = format!("{}\u{202e}", "x".repeat(5000));
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() <= 320, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let mut input = json!({"sequences": [["a","b"]], "min_support": 1});
    input[huge.as_str()] = json!(1);
    let e = handle_op("mine", &input).unwrap_err();
    assert!(
        e.message.len() <= 320,
        "field echo {} chars",
        e.message.len()
    );
    assert!(!e.message.contains('\u{202e}'));
}

#[test]
fn invisible_format_bidi_tokens_rejected() {
    for tok in [
        "a\u{200b}",
        "\u{feff}a",
        "a\u{2028}b",
        "a\u{202e}b",
        "a\u{2060}",
    ] {
        let s = vec![vec![tok.to_string(), "b".to_string()]];
        assert!(mine(&s, 1, 2).is_err(), "token {tok:?} accepted");
    }
}

#[test]
fn window_work_budget_fails_closed() {
    // 600k identical tokens at max_len 16 is ~9.6M windows; the
    // counting pass must refuse on a work budget instead of
    // cloning every window.
    let s = vec![vec!["a".to_string(); 600_000]];
    assert!(mine(&s, 1, 16).is_err(), "unbounded window work accepted");
}

#[test]
fn checked_in_manifest_json_matches_code() {
    let text = include_str!("../manifests/subsequence-mining.v1.json");
    let file: serde_json::Value = serde_json::from_str(text).unwrap();
    let code = serde_json::to_value(manifest()).unwrap();
    assert_eq!(
        file["contracts"][0]["input_schema"], code["contracts"][0]["input_schema"],
        "checked-in manifest schema is stale/open"
    );
}

#[test]
fn stdin_input_capped() {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-subsequence-mining"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let payload = vec![b' '; 64 * 1024 * 1024 + 1];
    let _ = child.stdin.take().unwrap().write_all(&payload);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("too large"), "stderr: {stderr}");
}
