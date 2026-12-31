//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_etl_flows::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-etl-flows"))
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
fn valid_semantics_preserved_wave102() {
    let o = handle_op(
        "accounting",
        &json!({"items_in":10,"outcomes":7,"unchanged_skipped":3}),
    )
    .unwrap();
    assert_eq!(o["holds"], json!(true));
    let o = handle_op("guard_verdict", &json!({"checks":[{"status":"Passed"}]})).unwrap();
    assert_eq!(o["verdict"], json!("Pass"));
    let o = handle_op(
        "harness_verdict",
        &json!({"suites":[{"status":"Passed","gating":true}]}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("Released"));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle(
        "accounting",
        json!({"items_in":1,"outcomes":1,"unchanged_skipped":0}),
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("etl-flows.v1.json");
    let c = manifest().contracts;
    let items = &c[1].input_schema["properties"]["checks"]["items"];
    assert_eq!(items["properties"]["status"]["enum"][0], json!("Passed"));
    assert_eq!(items["properties"]["id"]["maxLength"], json!(4096));
    assert_eq!(
        c[2].input_schema["properties"]["suites"]["items"]["properties"]["gating"]["type"],
        json!("boolean")
    );
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(
        br#"{"op":"accounting","input":{"items_in":1,"outcomes":1,"unchanged_skipped":0}}"#,
        "accounting",
    );
}

#[test]
fn canonical_element_identity_wave102() {
    // id/name were non-blank/unpadded only: a bidi lookalike id
    // evaded duplicate detection beside the plain id.
    let v = json!({"checks":[{"status":"Passed","id":"a"},{"status":"Passed","id":"a\u{202e}"}]});
    assert!(
        handle_op("guard_verdict", &v).is_err(),
        "lookalike id accepted"
    );
    let v = json!({"suites":[{"status":"Passed","name":"s\u{200b}"}]});
    assert!(
        handle_op("harness_verdict", &v).is_err(),
        "lookalike name accepted"
    );
}

#[test]
fn total_element_budget_no_whole_clone_wave102() {
    // Each element was capped at 4096 serialized bytes but the
    // whole array was cloned before validation with no total
    // budget: 3000 x ~3900-byte elements passed whole.
    let checks: Vec<serde_json::Value> = (0..3000)
        .map(|_| json!({"status":"Passed","note":"x".repeat(3900)}))
        .collect();
    let e = handle_op("guard_verdict", &json!({"checks":checks})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
