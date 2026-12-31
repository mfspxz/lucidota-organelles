//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_gauntlet::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-gauntlet"))
        .args(args)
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
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = format!(r#"{{"op":"{op}"}}"#);
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn valid_semantics_preserved_wave105() {
    let o = handle_op("prompt", &json!({"code":"fn main(){}"})).unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("fn main(){}"));
    let o = handle_op(
        "parse_response",
        &json!({"content":"{\"score\":7,\"verdict\":\"ok\"}"}),
    )
    .unwrap();
    assert_eq!(o["ok"], json!(true));
    let o = handle_op(
        "decision",
        &json!({"result":{"score":7,"gen":1,"name":"alpha"}}),
    )
    .unwrap();
    assert_eq!(o["dst"], json!("gen1_alpha"));
    let o = handle_op("leaderboard", &json!({"results":[{"score":7},{"score":3}]})).unwrap();
    assert_eq!(o["survivors"], json!(1));
    assert_eq!(o["survival_rate"], json!("50.0%"));
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("prompt", json!({"code":"x"}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("gauntlet.v1.json");
    let c = manifest().contracts;
    let r = &c[2].input_schema["properties"]["result"];
    assert_eq!(r["properties"]["score"]["minimum"], json!(1));
    assert_eq!(r["properties"]["score"]["maximum"], json!(10));
    assert_eq!(r["properties"]["verdict"]["maxLength"], json!(4096));
    assert_eq!(
        c[3].input_schema["properties"]["results"]["items"]["properties"]["score"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[3].input_schema["properties"]["generated_at"]["minLength"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(br#"{"op":"prompt","input":{"code":"x"}}"#, "prompt");
}
#[test]
fn verdict_and_stamp_bounds_wave105() {
    // Verdict/bright_spot had no length bound in decision/parse, and
    // generated_at accepted invisible/bidi lookalikes.
    let big = "x".repeat(5000);
    assert!(handle_op("decision", &json!({"result":{"score":3,"verdict":big}})).is_err());
    assert!(handle_op("decision", &json!({"result":{"score":3,"bright_spot":big}})).is_err());
    let content = format!("{{\"score\":3,\"verdict\":\"{}\"}}", "x".repeat(5000));
    assert_eq!(
        handle_op("parse_response", &json!({"content":content})).unwrap()["ok"],
        json!(false)
    );
    assert!(handle_op(
        "leaderboard",
        &json!({"results":[],"generated_at":"2026\u{200b}-01-01"})
    )
    .is_err());
    assert!(handle_op(
        "leaderboard",
        &json!({"results":[],"generated_at":"\u{202e}2026"})
    )
    .is_err());
}
#[test]
fn leaderboard_total_payload_budget_wave105() {
    // Result count and per-entry payload were capped, total was not:
    // 3000 entries x ~3900-byte verdicts were serialized/cloned/sorted
    // with no total bound.
    let results: Vec<serde_json::Value> = (0..3000)
        .map(|_| json!({"score":7,"verdict":"x".repeat(3900)}))
        .collect();
    let e = handle_op("leaderboard", &json!({"results":results})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
