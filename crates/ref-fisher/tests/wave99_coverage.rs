//! Wave99 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_fisher::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-fisher"))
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
fn valid_semantics_preserved_wave99() {
    let o = handle_op("beam", &json!({"theta":0,"center":0,"width":1})).unwrap();
    assert_eq!(o["intensity"], json!(1.0));
    let o = handle_op(
        "best_angle",
        &json!({"candidates":[0,1],"center":0,"width":1}),
    )
    .unwrap();
    assert_eq!(o["theta"], json!(1.0));
}

#[test]
fn error_echoes_bounded_and_masked_wave99() {
    // Unknown op/field were echoed whole: unbounded length, bidi/format
    // characters passed through into error text.
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"theta":0,"center":0,"width":1});
    v[big.clone()] = json!(1);
    let e = handle_op("beam", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave99() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/fisher.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    // Schema declared bare width (handler requires positive) and
    // admitted empty candidates (handler refuses).
    let c = manifest().contracts;
    for contract in &c {
        assert_eq!(
            contract.input_schema["properties"]["width"]["minimum"],
            json!(0),
            "{} width unbounded in schema",
            contract.op
        );
    }
    assert_eq!(
        c[2].input_schema["properties"]["candidates"]["minItems"],
        json!(1),
        "empty candidates admitted in schema"
    );
}

#[test]
fn mistyped_scalar_not_masked_by_candidates_wave99() {
    // best_angle converted candidates before parsing center/width, so a
    // mistyped scalar was masked by candidate element errors.
    let e = handle_op(
        "best_angle",
        &json!({"candidates":[null],"center":"x","width":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("center"), "{}", e.message);
    let e = handle_op(
        "best_angle",
        &json!({"candidates":[null],"center":0,"width":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("width"), "{}", e.message);
}

#[test]
fn stdin_capped_wave99() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"beam","input":{"theta":0,"center":0,"width":1}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
}

#[test]
fn envelope_exact_and_cli_refused_wave99() {
    // Mistyped op became "", missing input became null, extra envelope
    // fields and unknown CLI args were ignored, --manifest accepted
    // trailing junk.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"beam"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = br#"{"op":"beam","input":{"theta":0,"center":0,"width":1}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(
        &["--bogus"],
        br#"{"op":"beam","input":{"theta":0,"center":0,"width":1}}"#,
    );
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, out, _e) = run_bin(
        &[],
        br#"{"op":"beam","input":{"theta":0,"center":0,"width":1}}"#,
    );
    assert!(ok && out.contains("intensity"), "{out}");
}
