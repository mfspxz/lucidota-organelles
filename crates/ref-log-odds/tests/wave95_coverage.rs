//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-log-odds"))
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
fn envelope_and_stdin_strict(valid: &[u8], marker: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let mut extra = valid.to_vec();
    extra.insert(extra.len() - 1, b',');
    // rebuild a known-bad envelope instead of splicing JSON text
    let _ = extra;
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"x"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains(marker), "{out}");
}

use ref_log_odds::{combine, convert, handle_op, manifest};
use serde_json::json;

#[test]
fn valid_combine_convert_preserved_wave95() {
    let o = combine(&json!({"prior_prob":0.25,"evidence":[
        {"name":"a","likelihood_ratio":3.0},
        {"name":"b","sensitivity":0.8,"false_positive_rate":0.2,"observed":false}]}))
    .unwrap();
    // odds 1/3 * 3 * (0.2/0.8) = 1/4, p = 0.2
    assert!((o["posterior_prob"].as_f64().unwrap() - 0.2).abs() < 1e-12);
    let c = convert(&json!({"prob":0.2})).unwrap();
    assert!((c["odds"].as_f64().unwrap() - 0.25).abs() < 1e-12);
}

#[test]
fn invisible_evidence_names_rejected() {
    for name in [
        "a\u{200b}",
        "\u{feff}a",
        "a\u{202e}b",
        "a\u{2060}",
        "a\u{00ad}",
    ] {
        assert!(
            combine(&json!({"prior_prob":0.5,"evidence":[
                {"name":name,"likelihood_ratio":2.0}]}))
            .is_err(),
            "invisible name accepted: {name:?}"
        );
    }
    // lookalike duplicate of "a" must not double-count beside "a"
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":2.0},
        {"name":"a\u{200b}","likelihood_ratio":2.0}]}))
    .is_err());
}

#[test]
fn integer_lr_beyond_exact_range_rejected() {
    // 2^53+1 rounds to 2^53 as f64: output LR/log would silently differ
    // from the integer the caller stated.
    let e = combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":9007199254740993i64}]}))
    .unwrap_err();
    assert!(e.message.contains("exact"), "{}", e.message);
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":9007199254740992i64}]}))
    .is_ok());
}

#[test]
fn error_echoes_bounded_and_masked_wave95() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op("convert", &json!({"prob":0.5, big.clone():1})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
    let e = combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":2.0},
        {"name":"a","likelihood_ratio":2.0}]}))
    .unwrap_err();
    assert!(e.message.contains("duplicate"), "{}", e.message);
}

#[test]
fn manifest_file_and_nested_schema_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/log-odds.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let ev = &m.contracts[0].input_schema["properties"]["evidence"]["items"];
    assert_eq!(
        ev["additionalProperties"],
        json!(false),
        "evidence items open: {ev}"
    );
    assert_eq!(ev["properties"]["name"]["maxLength"], json!(256));
    assert_eq!(
        m.contracts[0].input_schema["properties"]["prior_prob"]["minimum"],
        json!(0)
    );
    assert_eq!(
        m.contracts[0].input_schema["properties"]["prior_prob"]["maximum"],
        json!(1)
    );
}

#[test]
fn stdin_and_envelope_strict_wave95() {
    let (ok, _o, _e) = run_bin(br#"{"op":"convert","input":{"prob":0.5},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    envelope_and_stdin_strict(br#"{"op":"convert","input":{"prob":0.5}}"#, "log_odds");
}
