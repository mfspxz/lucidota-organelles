//! Wave98 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_domain_pack::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-domain-pack"))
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

#[test]
fn valid_semantics_preserved_wave98() {
    let o = handle_op("payload", &json!({"prompt":"hi"})).unwrap();
    assert_eq!(o["max_tokens"], json!(2500));
    assert_eq!(o["temperature"], json!(0.15));
    let o = handle_op(
        "strip_fences",
        &json!({"content":"```rust\nfn main() {}\n```"}),
    )
    .unwrap();
    assert_eq!(o["code"], json!("fn main() {}"));
    let o = handle_op("workorders", &json!({})).unwrap();
    assert_eq!(o["workorders"].as_array().unwrap().len(), 9);
}

#[test]
fn error_echoes_bounded_and_masked_wave98() {
    // Unknown op/field were echoed whole: unbounded length, bidi/format
    // characters passed through into error text.
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"prompt":"hi"});
    v[big.clone()] = json!(1);
    let e = handle_op("payload", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave98() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/domain-pack.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    // Manifest file was a stale open schema disagreeing with the
    // bounded code schemas; prompt/content also lacked minLength
    // though the handler refuses blank values.
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    assert_eq!(
        m.contracts[1].input_schema["properties"]["prompt"]["minLength"],
        json!(1)
    );
    assert_eq!(
        m.contracts[2].input_schema["properties"]["content"]["minLength"],
        json!(1)
    );
}

#[test]
fn stdin_capped_wave98() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"payload","input":{"prompt":"hi"}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
}

#[test]
fn envelope_exact_wave98() {
    // Mistyped op became "", missing input became null, extra envelope
    // fields were ignored.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"payload"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = br#"{"op":"payload","input":{"prompt":"hi"}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(&[], br#"{"op":"payload","input":{"prompt":"hi"}}"#);
    assert!(ok && out.contains("max_tokens"), "{out}");
}

#[test]
fn cli_args_refused_wave98() {
    // Unknown CLI args were ignored; --manifest with trailing junk
    // still printed the manifest.
    let (ok, _o, _e) = run_bin(&["--bogus"], br#"{"op":"payload","input":{"prompt":"hi"}}"#);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
}
