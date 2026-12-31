//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hammer_audit::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hammer-audit"))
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
    let o = handle_op("prompt", &json!({"path":"scripts/a.py","content":"x=1"})).unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("scripts/a.py"));
    let o = handle_op(
        "parse_response",
        &json!({"text":"{\"violations\":[],\"verdict\":\"CLEAN\"}"}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("CLEAN"));
    let o = handle_op(
        "receipt",
        &json!({"findings":[{"violations":[],"verdict":"CLEAN"}],
        "ts":"2026-12-29T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(o["status"], json!("PASS"));
    let o = handle_op(
        "recent_filter",
        &json!({"changed":["scripts/a.py","src/b.py"],
        "existing":["scripts/a.py"]}),
    )
    .unwrap();
    assert_eq!(o["targets"], json!(["scripts/a.py"]));
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("recent_filter", json!({"changed":[],"existing":[]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("hammer-audit.v1.json");
    let c = manifest().contracts;
    let items = &c[2].input_schema["properties"]["findings"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["required"], json!(["violations", "verdict"]));
    assert_eq!(
        c[3].input_schema["properties"]["changed"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[0].input_schema["properties"]["path"]["minLength"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(
        br#"{"op":"recent_filter","input":{"changed":[],"existing":[]}}"#,
        "recent_filter",
    );
}
#[test]
fn canonical_identity_wave105() {
    // ident rejected control but not invisible/bidi lookalikes.
    assert!(handle_op(
        "prompt",
        &json!({"path":"scripts/a\u{200b}.py","content":"x"})
    )
    .is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed":["scripts/a\u{202e}.py"],
        "existing":["scripts/a\u{202e}.py"]})
    )
    .is_err());
    assert!(handle_op("receipt", &json!({"findings":[],"ts":"2026\u{200b}"})).is_err());
}
#[test]
fn total_text_budget_wave105() {
    // Counts and per-string chars were capped, totals were not:
    // receipt findings cloned into output, recent_filter paths cloned
    // by str_list, both unbounded in total.
    let findings: Vec<serde_json::Value> = (0..3000)
        .map(|_| {
            json!({
        "violations":[{"law":"SLOP","line":1,"detail":"x".repeat(3900)}],
        "verdict":"VIOLATIONS_FOUND"})
        })
        .collect();
    let e = handle_op("receipt", &json!({"findings":findings,"ts":"2026-12-29"})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
    let paths: Vec<String> = (0..3000)
        .map(|i| format!("scripts/{i}_{}.py", "a".repeat(3900)))
        .collect();
    let e = handle_op("recent_filter", &json!({"changed":paths,"existing":[]})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
