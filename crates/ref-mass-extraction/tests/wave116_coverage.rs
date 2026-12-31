use ref_mass_extraction::{handle_op, manifest};
use serde_json::json;
fn merge(
    records: serde_json::Value,
    labels: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    handle_op(
        "merge_labels",
        &json!({"records":records,"labels":labels,
        "source_file":"s.json","source_sha":"abc","now":"2026-01-01T00:00:00Z"}),
    )
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mass-extraction"))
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
fn valid_semantics_preserved_wave116() {
    let v = handle_op("extract_json", &json!({"text":"noise {\"a\": 1} tail"})).unwrap();
    assert_eq!(v["object"], json!({"a":1}));
    let v = merge(
        json!([{"id":"r1","full_text":"case"}]),
        json!([{"id":"r1","content_type":"case"}]),
    )
    .unwrap();
    assert_eq!(v["pairs"][0]["content_type"], json!("case"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("mass-extraction.v1.json");
    assert_eq!(schema(2, "records")["items"]["type"], json!("object"));
    assert_eq!(schema(2, "chunk_size")["minimum"], json!(1));
    assert_eq!(schema(3, "records")["items"]["type"], json!("object"));
    assert_eq!(schema(3, "labels")["items"]["type"], json!("object"));
    assert_eq!(schema(3, "source_file")["maxLength"], json!(4096));
    assert_eq!(schema(3, "source_sha")["maxLength"], json!(4096));
    assert_eq!(schema(3, "now")["maxLength"], json!(4096));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(
        br#"{"op":"extract_json","input":{"text":"{\"a\":1}"}}"#,
        "extract_json",
    );
}
#[test]
fn identity_canonical_wave116() {
    // Bidi/invisible lookalikes passed identity_ok (label-id trim is
    // pinned by the wave83 guard and preserved).
    let mut bad = json!({"records":[{"id":"r1"}],"labels":[{"id":"r1"}],
        "source_file":"s\u{202e}","source_sha":"abc"});
    assert!(handle_op("merge_labels", &bad).is_err());
    bad["source_file"] = json!("s\u{200b}");
    assert!(handle_op("merge_labels", &bad).is_err());
    assert!(merge(json!([{"id":"r1"}]), json!([{"id":"r1\u{200b}"}])).is_err());
}
#[test]
fn extract_json_later_valid_object_wave116() {
    // An invalid brace block before the real object hid it entirely.
    let v = handle_op("extract_json", &json!({"text":"{bad} {\"a\": 1}"})).unwrap();
    assert_eq!(v["object"], json!({"a":1}));
    let v = handle_op("extract_json", &json!({"text":"{\"x\": {bad}} {\"b\": 2}"})).unwrap();
    assert_eq!(v["object"], json!({"b":2}));
}
#[test]
fn truncated_text_grapheme_wave116() {
    // 2000-char truncation split a combining sequence at the boundary.
    let text = format!("{}e\u{301}xyz", "a".repeat(1999));
    let v = merge(json!([{"id":"r1","full_text":text}]), json!([])).unwrap();
    let content = v["pairs"][0]["training_pair"]["messages"][1]["content"]
        .as_str()
        .unwrap();
    assert!(
        content.ends_with("e\u{301}"),
        "split cluster: ...{:?}",
        &content[content.len() - 8..]
    );
    assert_eq!(content.chars().count(), 2001);
}
