//! Wave100 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_subjective_logic::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-subjective-logic"))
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
#[allow(dead_code)]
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

fn opinion(b: f64, d: f64, u: f64, a: f64) -> serde_json::Value {
    json!({"belief":b,"disbelief":d,"uncertainty":u,"base_rate":a})
}
#[test]
fn valid_semantics_preserved_wave100() {
    let o = handle_op(
        "fuse",
        &json!({"a":opinion(0.8,0.0,0.2,0.5),"b":opinion(0.8,0.0,0.2,0.5)}),
    )
    .unwrap();
    assert!((o["fused"]["belief"].as_f64().unwrap() - 0.32 / 0.36).abs() < 1e-12);
    let o = handle_op(
        "discount",
        &json!({"trust":opinion(1.0,0.0,0.0,0.5),"opinion":opinion(0.8,0.1,0.1,0.3)}),
    )
    .unwrap();
    assert!((o["discounted"]["belief"].as_f64().unwrap() - 0.8).abs() < 1e-12);
}

#[test]
fn error_echoes_bounded_and_masked_wave100() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"a":opinion(0.8,0.0,0.2,0.5),"b":opinion(0.8,0.0,0.2,0.5)});
    v[big.clone()] = json!(1);
    let e = handle_op("fuse", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave100() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/subjective-logic.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    // Schema already tight (nested opinion bounds); manifest file was
    // the stale open schema. No algorithmic defect counted here.
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["a"]["properties"]["belief"]["maximum"],
        json!(1)
    );
}

#[test]
fn stdin_capped_wave100() {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"fuse","input":{"a":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5},"b":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5}}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
}
#[test]
fn envelope_exact_wave100() {
    let valid: &[u8] = br#"{"op":"fuse","input":{"a":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5},"b":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5}}}"#;
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"fuse"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&[], valid);
    assert!(ok, "valid envelope refused");
}
#[test]
fn cli_args_refused_wave100() {
    let valid: &[u8] = br#"{"op":"fuse","input":{"a":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5},"b":{"belief":0.8,"disbelief":0,"uncertainty":0.2,"base_rate":0.5}}}"#;
    let (ok, _o, _e) = run_bin(&["--bogus"], valid);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
}
