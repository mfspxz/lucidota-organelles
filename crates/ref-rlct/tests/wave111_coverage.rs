use ref_rlct::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rlct"))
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

#[test]
fn valid_semantics_preserved_wave111() {
    let v = handle_op(
        "bic",
        &json!({"log_likelihood": -10, "n_params": 2, "n_samples": 100}),
    )
    .unwrap();
    assert!((v["bic"].as_f64().unwrap() - 29.210340371976184).abs() < 1e-9);
    let v = handle_op("waic", &json!({"log_likelihoods": [[0, -2], [-1, -1]]})).unwrap();
    assert!((v["waic"].as_f64().unwrap() - 5.132438339033945).abs() < 1e-9);
    let v = handle_op(
        "grokking_threshold",
        &json!({"lambda_memorize": 0.5, "lambda_generalize": 1.5, "n_train": 1000}),
    )
    .unwrap();
    assert_eq!(v["threshold"], json!(90));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("rlct.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["n_params"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[0].input_schema["properties"]["n_samples"]["minimum"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["log_likelihoods"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[2].input_schema["properties"]["losses"]["minItems"],
        json!(2)
    );
    assert_eq!(
        c[2].input_schema["properties"]["losses"]["items"]["minimum"],
        json!(0)
    );
    assert_eq!(c[3].input_schema["properties"]["m"]["default"], json!(1));
    assert_eq!(
        c[5].input_schema["properties"]["W_layers"]["items"]["items"]["items"]["type"],
        json!("number")
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(
        br#"{"op":"bic","input":{"log_likelihood":-10,"n_params":2,"n_samples":100}}"#,
        "bic",
    );
}
#[test]
fn bic_fractional_counts_wave111() {
    // Parameter/sample counts are integers; fractional counts were
    // accepted and produced a BIC for a fractional model.
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood": -10, "n_params": 0.5, "n_samples": 100})
    )
    .is_err());
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood": -10, "n_params": 2, "n_samples": 1.5})
    )
    .is_err());
}
#[test]
fn estimate_tiny_loss_not_clamped_wave111() {
    // losses were clamped to 1e-300 before ln: a genuine 1e-320 loss
    // flipped the estimated slope sign.
    let v = handle_op(
        "estimate_rlct",
        &json!({"losses": [1e-320, 1e-310], "n_values": [10, 100]}),
    )
    .unwrap();
    let lam = v["lambda_rlct"].as_f64().unwrap();
    assert!((lam - 33.21929701022343).abs() < 1e-6, "{lam}");
}
#[test]
fn activation_nonfinite_rejected_wave111() {
    // Pre-activations overflowed to inf/NaN and were silently counted
    // as patterns (inf > 0, NaN > 0 is false).
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers": [[[1e308]]], "x_samples": [[1e308]]})
    )
    .is_err());
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers": [[[1e308]], [[0]]], "x_samples": [[1e308]]})
    )
    .is_err());
}
