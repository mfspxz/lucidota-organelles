//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_simhash::{fingerprint, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-simhash"))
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
fn valid_fingerprint_and_distance_preserved() {
    let a = handle_op("fingerprint", &json!({"features":["Alpha","beta"]})).unwrap();
    let b = handle_op("fingerprint", &json!({"features":["beta","alpha"]})).unwrap();
    assert_eq!(a["fingerprint"], b["fingerprint"]);
    let d = handle_op(
        "distance",
        &json!({"a":"0000000000000000","b":"ffffffffffffffff"}),
    )
    .unwrap();
    assert_eq!(d["hamming"], 64);
}

#[test]
fn invisible_and_bidi_tokens_rejected() {
    // Case was folded and padding/control refused (wave61), but
    // ZWSP/BOM/bidi/word-joiner tokens hashed as lookalike identities.
    for tok in [
        "\u{200b}alpha",
        "alpha\u{202e}",
        "\u{feff}alpha",
        "alpha\u{2060}",
        "al\u{200d}pha",
    ] {
        assert!(
            fingerprint(&[(tok.into(), 1.0)]).is_err(),
            "token {tok:?} accepted"
        );
        assert!(handle_op("fingerprint", &json!({"features":[tok]})).is_err());
    }
}

#[test]
fn token_cap_is_chars_not_bytes() {
    // 256 cap was bytes: a 200-char multibyte token (400 bytes) was
    // refused though the declared cap is a character cap.
    let tok = "\u{e9}".repeat(200);
    assert!(fingerprint(&[(tok, 1.0)]).is_ok());
    let tok = "\u{e9}".repeat(257);
    assert!(fingerprint(&[(tok, 1.0)]).is_err());
}

#[test]
fn error_echoes_bounded_and_masked() {
    let big = "x".repeat(100_000) + "\u{202e}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let e = handle_op(
        "fingerprint",
        &json!({"features":[{"token":"a", big.clone():1}]}),
    )
    .unwrap_err();
    assert!(
        e.message.len() <= 200,
        "field echo {} chars",
        e.message.len()
    );
    assert!(!e.message.contains('\u{202e}'));
}

#[test]
fn manifest_file_regenerated() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/simhash.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "checked-in manifest stale"
    );
}

#[test]
fn stdin_bounded_and_envelope_strict() {
    let mut input = vec![b' '; 17 * 1024 * 1024];
    input.extend_from_slice(br#"{"op":"fingerprint","input":{"features":["a"]}}"#);
    let (ok, _o, err) = run_bin(&input);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, _e) = run_bin(br#"{"op":"fingerprint","input":{"features":["a"]},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, out, _e) = run_bin(br#"{"op":"fingerprint","input":{"features":["a"]}}"#);
    assert!(ok && out.contains("fingerprint"), "{out}");
}
