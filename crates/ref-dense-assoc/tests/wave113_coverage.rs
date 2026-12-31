use ref_dense_assoc::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-dense-assoc"))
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
fn valid_semantics_preserved_wave113() {
    let out = handle_op("energy", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert!((out["energy"].as_f64().unwrap() + 0.8132616875182228).abs() < 1e-12);
    let out = handle_op("update", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert!((out["xi"][0].as_f64().unwrap() - 0.7310585786300049).abs() < 1e-12);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("dense-assoc.v1.json");
    assert_eq!(schema(0, "xi")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "M")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(0, "beta")["default"], json!(1));
    assert_eq!(schema(2, "steps")["default"], json!(10));
    assert_eq!(schema(2, "tol")["default"], json!(1e-6));
    assert_eq!(schema(3, "d")["type"], json!("integer"));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(br#"{"op":"capacity","input":{"d":4}}"#, "capacity");
}
#[test]
fn dot_summation_order_wave113() {
    // Row dot 1e16 + 100x1 - 1e16 summed in input order lost the 100:
    // energy was 51 instead of -100 + 51 = -49.
    let mut row = vec![1e16];
    row.extend(vec![1.0; 100]);
    row.push(-1e16);
    let out = handle_op("energy", &json!({"xi": vec![1.0; 102], "M": [row]})).unwrap();
    assert!(
        (out["energy"].as_f64().unwrap() + 49.0).abs() < 1e-9,
        "{out}"
    );
}
#[test]
fn weighted_sum_order_wave113() {
    // Uniform weights over [1e16, 100x1, -1e16] summed in input order
    // lost the 100/102 contribution.
    let mut m: Vec<Vec<f64>> = vec![vec![1e16]];
    m.extend(vec![vec![1.0]; 100]);
    m.push(vec![-1e16]);
    let out = handle_op("update", &json!({"xi":[0], "M": m})).unwrap();
    let got = out["xi"][0].as_f64().unwrap();
    assert!((got - 100.0 / 102.0).abs() < 0.02, "{got}");
}
#[test]
fn retrieve_tol_equality_wave113() {
    // delta == tol was not converged (strict <): one extra step ran.
    let out = handle_op("retrieve", &json!({"xi":[0],"M":[[1]],"steps":10,"tol":1})).unwrap();
    assert_eq!(out["converged"], json!(true));
    assert_eq!(out["steps"], json!(1), "{out}");
    assert_eq!(out["xi"], json!([1.0]));
}
