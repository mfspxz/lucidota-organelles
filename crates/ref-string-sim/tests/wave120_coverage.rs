// Wave120: ref-string-sim 20 -> 26. Composition: 1 valid + 4 defect + 1 guard.
use ref_string_sim::{basename, handle_op, jaro, jaro_winkler, manifest, normalized_levenshtein};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-string-sim"))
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
fn valid_semantics_preserved_wave120() {
    let v = handle_op("similarity", &json!({"a": "MARTHA", "b": "MARHTA"})).unwrap();
    assert!((v["jaro_winkler"].as_f64().unwrap() - 0.9611111111111111).abs() < 1e-12);
    // Padded/control content is data, not identity (pinned wave86).
    assert!(handle_op("similarity", &json!({"a": " a\n", "b": "a"})).is_ok());
    let (ok, out, _) = run_bin(&[], br#"{"op":"similarity","input":{"a":"abc","b":"abc"}}"#);
    assert!(ok && out.contains("\"jaro_winkler\":1.0"), "{out}");
    let (ok, out, _) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"string-sim\""), "{out}");
}

#[test]
fn defect_manifest_file_stale_wave120() {
    let path = format!(
        "{}/manifests/string-sim.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave120() {
    // Unknown CLI args and trailing junk after --manifest were ignored.
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    // Lenient envelope: extra field, missing input, mistyped op, non-object.
    for bad in [
        &br#"{"op":"similarity","input":{"a":"x","b":"y"},"extra":1}"#[..],
        br#"{"op":"similarity"}"#,
        br#"{"op":7,"input":{"a":"x","b":"y"}}"#,
        br#"["similarity"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    // Unbounded stdin: a valid envelope padded past 16MiB must be refused.
    let mut big = br#"{"op":"similarity","input":{"a":"x","b":"y"}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_bidi_invisible_error_echo_wave120() {
    // bounded() replaced controls but echoed bidi/invisible lookalikes raw.
    let mut obj = serde_json::Map::new();
    obj.insert("a".into(), json!("x"));
    obj.insert("b".into(), json!("y"));
    obj.insert("a\u{202e}b".into(), json!(1));
    let e = handle_op("similarity", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{}", e.message);
    let e = handle_op("x\u{200b}y", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{200b}'), "{}", e.message);
    assert_eq!(e.code, "not_found");
}

#[test]
fn defect_basename_windows_separator_wave120() {
    // basename only split on '/', so a Windows path came back whole.
    assert_eq!(basename("a\\b\\c.rs"), "c.rs");
    assert_eq!(basename("a/b\\c.rs"), "c.rs");
    assert_eq!(basename("a\\b\\"), "");
    // Pinned Unix semantics preserved.
    assert_eq!(basename("a/b/c.rs"), "c.rs");
    assert_eq!(basename("a/b/"), "");
    assert_eq!(basename(""), "");
}

#[test]
fn guard_unicode_char_semantics_wave120() {
    // Char-based (not byte/grapheme) semantics, pinned as-is: precomposed
    // vs combining sequence share no chars; emoji is one char.
    assert_eq!(jaro("\u{e9}", "e\u{301}"), 0.0);
    assert_eq!(normalized_levenshtein("\u{e9}", "e\u{301}"), 0.0);
    let v = jaro("\u{1f600}a", "\u{1f600}b");
    assert!((v - 2.0 / 3.0).abs() < 1e-12, "{v}");
    assert_eq!(jaro_winkler("\u{1f600}a", "\u{1f600}b"), v);
    assert_eq!(normalized_levenshtein("\u{1f600}a", "\u{1f600}b"), 0.5);
}
