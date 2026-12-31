//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_sparse_wta::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-sparse-wta"))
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
fn valid_semantics_preserved_wave101() {
    let out = handle_op("expand", &json!({"values":[2,-1],"m":8,"salt":"s"})).unwrap();
    assert_eq!(
        out["vector"],
        json!([1.0, 1.0, 0.0, -1.0, 0.0, 0.0, 2.0, -2.0])
    );
    assert_eq!(
        handle_op("top_k_mask", &json!({"values":[3,1,3,2],"k":2})).unwrap()["mask"],
        json!([1, 0, 1, 0])
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":[1,0],"b":[1,1]})).unwrap()["hamming"],
        json!(1)
    );
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("top_k_mask", json!({"values":[1],"k":1}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("sparse-wta.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["m"]["maximum"],
        json!(10000000)
    );
    assert_eq!(
        c[0].input_schema["properties"]["salt"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[2].input_schema["properties"]["a"]["maxItems"],
        json!(1000000)
    );
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(
        br#"{"op":"top_k_mask","input":{"values":[3,1],"k":1}}"#,
        "top_k_mask",
    );
}
#[test]
fn salt_work_budget_wave101() {
    // Salt is re-formatted and re-hashed per value per round: values
    // and salt were capped separately, their product was not
    // (1000000 values x 4096-byte salt = 12GB of hashing).
    let salt = "s".repeat(4096);
    let e = handle_op(
        "expand",
        &json!({"values":vec![1.0; 3000],"m":8,"salt":salt}),
    )
    .unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
    // Salt at cap with few values stays valid (pinned wave68).
    let salt = "s".repeat(4096);
    assert!(handle_op("expand", &json!({"values":[1],"m":4,"salt":salt})).is_ok());
}
#[test]
fn hamming_cap_not_masked_by_length_mismatch_wave101() {
    // Length mismatch was checked before the cap, masking it.
    let e = handle_op("hamming", &json!({"a":vec![0.0; 1_000_001],"b":[0.0]})).unwrap_err();
    assert!(e.message.contains("out of range"), "{}", e.message);
}
