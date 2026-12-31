use ref_krampus_chrono::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-chrono"))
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
    let missing = ["{\"op\":\"", op, "\"}"].concat();
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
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
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave117() {
    let v = handle_op("parse", &json!({"raw":"2026-01-01"})).unwrap();
    assert_eq!(v["epoch"], json!(1767225600.0));
    let v = handle_op("parse", &json!({"raw":"Jan 1st, 2026"})).unwrap();
    assert_eq!(v["epoch"], json!(1767225600.0));
    let v = handle_op("circadian", &json!({"timestamps":[0.0],"bins":4})).unwrap();
    assert_eq!(v["curve"].as_array().unwrap().len(), 4);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("krampus-chrono.v1.json");
    assert_eq!(schema(1, "mtime")["minimum"], json!(0));
    assert_eq!(schema(1, "mtime")["maximum"], json!(253402300800i64));
    assert_eq!(schema(1, "birthtime")["maximum"], json!(253402300800i64));
    assert_eq!(schema(3, "timestamps")["items"]["type"], json!("number"));
    assert_eq!(schema(3, "bins")["minimum"], json!(1));
    assert_eq!(schema(3, "bins")["default"], json!(48));
    assert_eq!(schema(3, "sigma")["default"], json!(1.35));
    assert_eq!(schema(4, "a_times")["minItems"], json!(1));
    assert_eq!(schema(4, "bins")["minimum"], json!(2));
    assert_eq!(schema(4, "dead_quantile")["minimum"], json!(0));
    assert_eq!(schema(4, "dead_quantile")["maximum"], json!(1));
    assert_eq!(schema(4, "dead_quantile")["default"], json!(0.3));
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(br#"{"op":"parse","input":{"raw":"2026-01-01"}}"#, "parse");
}
#[test]
fn path_canonical_identity_wave117() {
    for path in [
        "2026-01-01\u{202e}.md",
        "a\u{200b}2026-01-01.md",
        "x\u{feff}.md",
    ] {
        assert!(
            handle_op("candidates", &json!({"path":path})).is_err(),
            "{path:?}"
        );
    }
    assert!(handle_op("candidates", &json!({"path":"2026-01-01.md"})).is_ok());
}
#[test]
fn parse_anchored_and_offset_needs_time_wave117() {
    // Embedded month-name, wrong ordinal, and date-only offset all parsed.
    for raw in [
        "see Jan 5, 2026 please",
        "Jan 5st, 2026",
        "Jan 1nd, 2026",
        "2026-01-01+05:00",
        "2026-01-01Z",
    ] {
        let v = handle_op("parse", &json!({"raw":raw})).unwrap();
        assert!(v["epoch"].is_null(), "{raw} -> {v}");
    }
    // Correct ordinals and timed offsets still parse.
    for raw in [
        "Jan 2nd, 2026",
        "Jan 3rd, 2026",
        "Jan 11th, 2026",
        "2026-01-01T01:00:00+01:00",
    ] {
        let v = handle_op("parse", &json!({"raw":raw})).unwrap();
        assert!(v["epoch"].is_number(), "{raw} -> {v}");
    }
    // Month-name search inside candidate text still works.
    let v = handle_op(
        "candidates",
        &json!({"path":"x.md",
        "text":"written Jan 5, 2026 by hand"}),
    )
    .unwrap();
    assert!(
        v["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["source"] == json!("content_month_name")),
        "{v}"
    );
}
#[test]
fn circadian_match_needs_two_bins_wave117() {
    // One bin is a constant curve; it scored 66/100 from dead-zone overlap.
    assert!(handle_op(
        "circadian_match",
        &json!({"a_times":[0.0],"b_times":[43200.0],"bins":1})
    )
    .is_err());
    assert!(handle_op(
        "circadian_match",
        &json!({"a_times":[0.0],"b_times":[0.0],"bins":2})
    )
    .is_ok());
}
