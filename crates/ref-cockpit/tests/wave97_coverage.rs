//! Wave97 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_cockpit::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cockpit"))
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
fn valid_semantics_preserved_wave97() {
    let o = handle_op(
        "metrics",
        &json!({"claims_with_evidence": 3, "total_claims_emitted": 4,
                "displayed_ok": 9, "unknown_displayed_as_ok": 1,
                "exports_missing_audit_step": 2}),
    )
    .unwrap();
    assert_eq!(o["anti_slop_ratio"], json!(0.75));
    assert_eq!(o["cockpit_honesty"], json!(0.9));
    assert_eq!(o["audit_debt"], json!(2));
}

#[test]
fn error_echoes_bounded_and_masked_wave97() {
    // Unknown op/field were echoed whole: unbounded length, bidi/format
    // characters passed through into error text.
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"claims_with_evidence": 1, "total_claims_emitted": 1,
                "displayed_ok": 1, "unknown_displayed_as_ok": 0,
                "exports_missing_audit_step": 0});
    v[big.clone()] = json!(1);
    let e = handle_op("metrics", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave97() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/cockpit.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let props = &m.contracts[0].input_schema["properties"];
    assert_eq!(props["claims_with_evidence"]["minimum"], json!(0));
    assert_eq!(
        props["exports_missing_audit_step"]["type"],
        json!("integer")
    );
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}

#[test]
fn stdin_capped_wave97() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"metrics","input":{"claims_with_evidence":1,"total_claims_emitted":1,"displayed_ok":1,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
}

#[test]
fn envelope_exact_wave97() {
    // Mistyped op became "", missing input became null, extra envelope
    // fields were ignored.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"metrics"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = br#"{"op":"metrics","input":{"claims_with_evidence":1,"total_claims_emitted":1,"displayed_ok":1,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(&[], br#"{"op":"metrics","input":{"claims_with_evidence":1,"total_claims_emitted":1,"displayed_ok":1,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0}}"#);
    assert!(ok && out.contains("anti_slop_ratio"), "{out}");
}

#[test]
fn cli_args_refused_wave97() {
    // Unknown CLI args were ignored; --manifest with trailing junk
    // still printed the manifest.
    let (ok, _o, _e) = run_bin(&["--bogus"], br#"{"op":"metrics","input":{"claims_with_evidence":1,"total_claims_emitted":1,"displayed_ok":1,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0}}"#);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
}
