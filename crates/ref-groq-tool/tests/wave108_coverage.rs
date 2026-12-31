use ref_groq_tool::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-tool"))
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
    let o = handle_op(
        "select",
        &json!({"route": "scout",
        "active": ["llama-3.3-70b-versatile"]}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    let o = handle_op(
        "payload",
        &json!({"model": "m", "system": "s", "prompt": "p"}),
    )
    .unwrap();
    assert_eq!(o["max_tokens"], json!(2048));
    assert_eq!(o["temperature"], json!(0.2));
    let o = handle_op("retry_sleep", &json!({"attempt": 3, "retries": 5})).unwrap();
    assert_eq!(o["sleep_secs"], json!(8));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("groq-tool.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["allow_preview"]["default"],
        json!(true)
    );
    assert_eq!(
        c[0].input_schema["properties"]["route"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["active"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["max_tokens"]["default"],
        json!(2048)
    );
    assert_eq!(
        c[1].input_schema["properties"]["temperature"]["default"],
        json!(0.2)
    );
    assert_eq!(
        c[1].input_schema["properties"]["json_mode"]["default"],
        json!(false)
    );
    assert_eq!(
        c[3].input_schema["properties"]["retries"]["default"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(br#"{"op":"routes","input":{}}"#, "routes");
}
#[test]
fn identity_lookalikes_wave108() {
    // Control-only identity check: bidi/invisible lookalikes passed as
    // model identities and were echoed into errors/payloads.
    assert!(handle_op(
        "select",
        &json!({"route": "scout", "active": ["m\u{202e}"]})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"route": "scout", "active": ["m"],
        "model_override": "m\u{200b}"})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"model": "m\u{2060}", "system": "s",
        "prompt": "p"})
    )
    .is_err());
}
#[test]
fn active_total_text_budget_wave108() {
    // 100k entries x 4096 chars cloned by str_list before any identity
    // check; per-entry cap with no total budget.
    let active: Vec<_> = (0..3000).map(|i| json!(format!("m{i:04090}"))).collect();
    assert!(handle_op("select", &json!({"route": "fallback", "active": active})).is_err());
}
#[test]
fn select_error_listing_bounded_wave108() {
    // Small-list echo printed 16 entries x 4096 chars verbatim (~65k).
    let active: Vec<_> = (0..16).map(|i| json!(format!("m{i:04090}"))).collect();
    let o = handle_op("select", &json!({"route": "fallback", "active": active})).unwrap();
    assert_eq!(o["ok"], json!(false));
    assert!(
        o["error"].as_str().unwrap().len() <= 2000,
        "error {} chars",
        o["error"].as_str().unwrap().len()
    );
}
