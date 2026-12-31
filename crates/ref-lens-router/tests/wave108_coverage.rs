use ref_lens_router::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lens-router"))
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

#[test]
fn valid_semantics_preserved_wave108() {
    let inp = json!({"raw_command": "go", "normalized_intent": "move", "context": {}});
    let o = handle_op("confidence", &inp).unwrap();
    assert_eq!(o["confidence_bps"], json!(7500));
    let o = handle_op("ternary_vector", &inp).unwrap();
    assert_eq!(o["ternary_vector"].as_array().unwrap().len(), 12);
    let o = handle_op("primitive_id", &inp).unwrap();
    let id = o["primitive_id"].as_i64().unwrap();
    assert!((0..25).contains(&id));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("lens-router.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[2].input_schema["properties"]["dims"]["default"],
        json!(12)
    );
    assert_eq!(
        c[4].input_schema["properties"]["dry_run"]["default"],
        json!(false)
    );
    assert_eq!(
        c[4].input_schema["properties"]["created_at"]["default"],
        json!("")
    );
    assert_eq!(
        c[0].input_schema["properties"]["raw_command"]["minLength"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(br#"{"op":"confidence","input":{"raw_command":"go","normalized_intent":"move","context":{}}}"#, "confidence");
}
#[test]
fn py_json_float_canonical_wave108() {
    // CPython json.dumps(1e20)="1e+20", (1e-05)="1e-05"; serde Number
    // printed "1e20"/"1e-5", so the payload hash diverged from Python.
    let inp = json!({"raw_command": "go", "normalized_intent": "move",
        "context": {"a": 1e20, "b": 1e-05, "c": 1.0}});
    let o = handle_op("payload_hash", &inp).unwrap();
    assert_eq!(
        o["payload_sha256"],
        json!("71afc4ab26ef1b81e7304016b086a82c811701535f139e7a2c46e81addddb4b2")
    );
}
#[test]
fn nul_separator_ambiguity_and_created_at_lookalikes_wave108() {
    // raw\0intent\0context: ("a\0b","c") and ("a","b\0c") hashed identically.
    for (raw, intent) in [("a\u{0}b", "c"), ("a", "b\u{0}c")] {
        assert!(handle_op(
            "ternary_vector",
            &json!({"raw_command": raw,
            "normalized_intent": intent, "context": {}})
        )
        .is_err());
    }
    // created_at echoed verbatim with bidi/invisible lookalikes intact.
    assert!(handle_op(
        "route_stub",
        &json!({"raw_command": "go",
        "normalized_intent": "move", "context": {},
        "created_at": "2026\u{202e}\u{200b}"})
    )
    .is_err());
}
#[test]
fn char_caps_not_byte_caps_wave108() {
    // 600k two-byte chars = 1.2MB bytes but 600k chars, under the
    // schema maxLength 1000000 (chars); byte counting rejected it.
    let s = "\u{e9}".repeat(600_000);
    let o = handle_op(
        "confidence",
        &json!({"raw_command": s,
        "normalized_intent": "move", "context": {}}),
    )
    .unwrap();
    assert_eq!(o["confidence_bps"], json!(7500));
    let o = handle_op(
        "payload_hash",
        &json!({"raw_command": "go",
        "normalized_intent": "move", "context": {"k": s}}),
    )
    .unwrap();
    assert_eq!(o["payload_sha256"].as_str().unwrap().len(), 64);
}
