//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_catalog::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-catalog"))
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
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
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
fn valid_semantics_preserved_wave103() {
    let o = handle_op("price_table", &json!({})).unwrap();
    assert_eq!(o["price"].as_array().unwrap().len(), 9);
    assert_eq!(o["price"][0]["id"], json!("llama-3.1-8b-instant"));
    let o = handle_op(
        "rank",
        &json!({"models":[
        {"id":"llama-3.1-8b-instant","object":"model","created":1,"owned_by":"Meta"},
        {"id":"zzz-unknown"}]}),
    )
    .unwrap();
    assert_eq!(o["default_model"], json!("llama-3.1-8b-instant"));
    assert_eq!(o["unknown_pricing_models"], json!(["zzz-unknown"]));
    assert_eq!(o["ranked_known"][0]["role"], json!("cheap_default"));
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle("price_table", json!({}));
    // Invalid/duplicate id echoes were unbounded (4096) + unmasked.
    let big = "x".repeat(4096) + "\u{202e}";
    let e = handle_op("rank", &json!({"models":[{"id":big}]})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "id echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("groq-catalog.v1.json");
    let c = manifest().contracts;
    let items = &c[0].input_schema["properties"]["models"]["items"];
    assert_eq!(items["properties"]["id"]["maxLength"], json!(4096));
    assert_eq!(items["properties"]["object"]["enum"][0], json!("model"));
    assert_eq!(items["properties"]["created"]["minimum"], json!(0));
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(br#"{"op":"price_table","input":{}}"#, "price_table");
}

#[test]
fn canonical_model_identity_wave103() {
    // Ids rejected whitespace/control but not invisible/bidi:
    // a lookalike id was a distinct unknown model beside the
    // plain id; owned_by had the same hole.
    let v = json!({"models":[{"id":"m"},{"id":"m\u{202e}"}]});
    assert!(handle_op("rank", &v).is_err(), "lookalike id accepted");
    let v = json!({"models":[{"id":"m","owned_by":"Meta\u{200b}"}]});
    assert!(
        handle_op("rank", &v).is_err(),
        "lookalike owned_by accepted"
    );
}

#[test]
fn total_entry_budget_wave103() {
    // Id text had a total budget; whole entries did not: 3000
    // entries x ~3900-byte extra fields were scanned with no
    // total bound.
    let models: Vec<serde_json::Value> = (0..3000)
        .map(|i| {
            json!({
        "id": format!("m{i}"), "note": "x".repeat(3900)})
        })
        .collect();
    let e = handle_op("rank", &json!({"models":models})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
