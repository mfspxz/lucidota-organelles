//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_korpus_text::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-korpus-text"))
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
fn valid_semantics_preserved_wave107() {
    let o = handle_op("minhash", &json!({"text":"a b c d e f"})).unwrap();
    assert_eq!(o["signature"].as_array().unwrap().len(), 64);
    assert_eq!(o["shingle_count"], json!(2));
    let o = handle_op("entropy", &json!({"text":"ab"})).unwrap();
    assert!((o["entropy"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op("vector_literal", &json!({"values":[32767,0,-32767]})).unwrap();
    assert_eq!(
        o["vector_literal"],
        json!("[1.00000000,0.00000000,-1.00000000]")
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("korpus-text.v1.json");
    let c = manifest().contracts;
    assert_eq!(c[0].input_schema["properties"]["k"]["default"], json!(64));
    assert_eq!(
        c[2].input_schema["properties"]["values"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["int16_max"]["default"],
        json!(32767)
    );
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(br#"{"op":"entropy","input":{"text":"ab"}}"#, "entropy");
}
#[test]
fn minhash_byte_work_budget_wave107() {
    // Work cap counted k * shingles, not bytes hashed: one 50k-char
    // shingle at k=4096 hashed ~200MB under a 4096-unit cap.
    let text = "a".repeat(50_000);
    let e = handle_op("minhash", &json!({"text":text,"k":4096})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
}
#[test]
fn vector_literal_negative_zero_rounding_wave107() {
    // Tiny negatives formatted as -0.00000000 (only exact -0.0 was fixed).
    let o = handle_op("vector_literal", &json!({"values":[-1e-12],"int16_max":1})).unwrap();
    assert_eq!(o["vector_literal"], json!("[0.00000000]"));
}
#[test]
fn vector_literal_empty_values_wave107() {
    assert!(handle_op("vector_literal", &json!({"values":[]})).is_err());
}
