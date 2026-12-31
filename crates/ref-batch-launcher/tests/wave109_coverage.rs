use ref_batch_launcher::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-batch-launcher"))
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
fn valid_semantics_preserved_wave109() {
    let o = handle_op("plan", &json!({"batches":[{},{}]})).unwrap();
    assert_eq!(o["launch_count"], json!(2));
    assert_eq!(o["selected_workers"], json!(2));
    let o = handle_op("command", &json!({"batch":{"x":1}})).unwrap();
    assert_eq!(o["cmd"][0], json!("python3"));
    assert!(o["cmd"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a == "llama-3.1-8b-instant"));
    let o = handle_op(
        "parse_launch",
        &json!({"stdout":"noise\nREPORT_PATH=/tmp/r.json\n","returncode":0}),
    )
    .unwrap();
    assert_eq!(o["report_path"], json!("/tmp/r.json"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("batch-launcher.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["batches"]["items"]["type"],
        json!("object")
    );
    assert_eq!(
        c[0].input_schema["properties"]["max_cloud_workers"]["default"],
        json!(24)
    );
    assert_eq!(
        c[1].input_schema["properties"]["python"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["python"]["default"],
        json!("python3")
    );
    assert_eq!(
        c[1].input_schema["properties"]["model"]["default"],
        json!("llama-3.1-8b-instant")
    );
    assert_eq!(
        c[1].input_schema["properties"]["max_tokens"]["default"],
        json!(256)
    );
    assert_eq!(
        c[1].input_schema["properties"]["execute"]["default"],
        json!(false)
    );
    assert_eq!(
        c[2].input_schema["properties"]["returncode"]["default"],
        json!(124)
    );
    assert_eq!(
        c[2].input_schema["properties"]["batch_size"]["maximum"],
        json!(9007199254740991u64)
    );
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(br#"{"op":"plan","input":{"batches":[{}]}}"#, "plan");
}
#[test]
fn argv_identity_injection_wave109() {
    // Bidi/invisible lookalikes in python/model/blockers; a model value
    // starting with '-' is parsed as a delegate flag, not a value; embedded
    // whitespace makes python/model non-identities.
    assert!(handle_op("command", &json!({"batch":{},"model":"llama\u{202e}"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"python":"python3\u{200b}"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":"--execute"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"python":"python3 -c"})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":"a b"})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":["b\u{2060}"]}})
    )
    .is_err());
}
#[test]
fn char_caps_not_byte_caps_wave109() {
    // Caps are stated in chars but measured in bytes: 600k two-byte chars
    // were rejected under a 1,000,000-char cap.
    let text = "é".repeat(600_000);
    assert!(handle_op("parse_launch", &json!({"stdout":text})).is_ok());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","stderr":text})).is_ok());
    assert!(handle_op("command", &json!({"batch":{"a":text}})).is_ok());
    assert!(handle_op("plan", &json!({"batches":[{"a":text}]})).is_ok());
}
#[test]
fn report_path_and_exact_numbers_wave109() {
    // report_path was echoed unbounded and with bidi/control characters.
    let long = format!("REPORT_PATH=/{}", "x".repeat(5000));
    assert!(handle_op("parse_launch", &json!({"stdout":long})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/tmp/r\u{202e}json"})
    )
    .is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"REPORT_PATH=/tmp/a\tb"})).is_err());
    // Integers beyond 2^53 lose identity through f64 consumers.
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"x","batch_size":9007199254740993u64})
    )
    .is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"x","elapsed_ms":9007199254740993u64})
    )
    .is_err());
}
