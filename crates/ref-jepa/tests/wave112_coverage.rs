use ref_jepa::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-jepa"))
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
fn valid_semantics_preserved_wave112() {
    let v = handle_op("encoder", &json!({"x":[1,1],"W_enc":[[3,0],[0,4]]})).unwrap();
    assert!((v["s"][0].as_f64().unwrap() - 0.6).abs() < 1e-12, "{v}");
    let z = json!([[1, 0], [0, 1]]);
    let v = handle_op("vicreg", &json!({"Z1":z,"Z2":z})).unwrap();
    assert!(
        (v["loss"].as_f64().unwrap() - 25.495000499900026).abs() < 1e-9,
        "{v}"
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("jepa.v1.json");
    assert_eq!(schema(0, "x")["items"]["type"], json!("number"));
    assert_eq!(
        schema(0, "W_enc")["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(schema(3, "X")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(5, "lambda_var")["default"], json!(25));
    assert_eq!(schema(5, "lambda_var")["maximum"], json!(1000000));
    assert_eq!(schema(5, "lambda_cov")["default"], json!(1));
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(
        br#"{"op":"encoder","input":{"x":[1,1],"W_enc":[[3,0],[0,4]]}}"#,
        "encoder",
    );
}
#[test]
fn matvec_scaled_cancellation_wave112() {
    // W@x overflowed termwise (inf + -inf = NaN) although the row dot
    // is exactly 0 and the normalized direction is [0,-1].
    let v = handle_op(
        "encoder",
        &json!({"x":[2,-2],"W_enc":[[1e308,1e308],[0,1]]}),
    )
    .unwrap();
    assert_eq!(v["s"], json!([0.0, -1.0]), "{v}");
}
#[test]
fn vicreg_cov_scaled_and_var_hinge_wave112() {
    // Constant 1e308 column: cov mean overflowed to inf, and the var
    // hinge used 0.0001/mx^2 = 0, reporting 1 instead of 0.99.
    let z = json!([[1e308, 1], [1e308, -1]]);
    let v = handle_op("vicreg", &json!({"Z1":z,"Z2":z})).unwrap();
    assert!(
        (v["var_loss"].as_f64().unwrap() - 0.99).abs() < 1e-12,
        "{v}"
    );
    assert_eq!(v["cov_loss"], json!(0.0), "{v}");
    assert!((v["loss"].as_f64().unwrap() - 24.75).abs() < 1e-9, "{v}");
}
#[test]
fn vicreg_zero_lambda_skips_term_wave112() {
    // lambda_cov=0 still computed cov (inf) and 0*inf = NaN rejected,
    // although the weighted loss is exactly 0.
    let z = json!([[1e200, 1e200], [-1e200, -1e200]]);
    let v = handle_op("vicreg", &json!({"Z1":z,"Z2":z,"lambda_cov":0})).unwrap();
    assert_eq!(v["loss"], json!(0.0), "{v}");
    assert_eq!(v["var_loss"], json!(0.0), "{v}");
}
