//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pruning::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pruning"))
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
fn valid_semantics_preserved_wave102() {
    let o = handle_op("probability", &json!({"t":0})).unwrap();
    assert_eq!(o["probability"], json!(1.0));
    let o = handle_op("prune_edges", &json!({"edges":[0,1,2,3,4],"t":5,"seed":0})).unwrap();
    assert_eq!(o["kept"], json!([0, 1, 2, 4]));
    assert_eq!(o["n_in"], json!(5));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle("probability", json!({"t":1}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("pruning.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[1].input_schema["properties"]["seed"]["maximum"],
        json!(9223372036854775807i64)
    );
    assert_eq!(
        c[1].input_schema["properties"]["seed"]["minimum"],
        json!(-9223372036854775808i64)
    );
    assert_eq!(
        c[1].input_schema["properties"]["edges"]["maxItems"],
        json!(100000)
    );
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(br#"{"op":"probability","input":{"t":1}}"#, "probability");
}

#[test]
fn edges_passthrough_total_budget_wave102() {
    // Edges pass through cloned with no total size budget: 100k
    // huge elements were cloned into kept/output whole.
    let edges = vec![json!("x".repeat(1_000_000)); 11];
    let e = handle_op("prune_edges", &json!({"edges":edges,"t":100,"seed":0})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}

#[test]
fn probability_log_domain_underflow_wave102() {
    // exp(-750) underflows to 0, so lam=1e308 gave p=0 although
    // exp(ln(1e308)-750) ~= 1.9e-18 is representable.
    let o = handle_op("probability", &json!({"t":1,"lam":1e308,"alpha":750})).unwrap();
    let p = o["probability"].as_f64().unwrap();
    assert!(p > 1e-18 && p < 3e-18, "finite probability lost: {p}");
    // Genuine underflow stays 0.
    let o = handle_op("probability", &json!({"t":1,"lam":1,"alpha":750})).unwrap();
    assert_eq!(o["probability"], json!(0.0));
}
