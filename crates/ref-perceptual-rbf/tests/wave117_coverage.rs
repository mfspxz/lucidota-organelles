use ref_perceptual_rbf::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-perceptual-rbf"))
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
fn valid_semantics_preserved_wave117() {
    let v = handle_op("euclidean", &json!({"a":[0.0,0.0],"b":[3.0,4.0]})).unwrap();
    assert_eq!(v["distance"], json!(5.0));
    let v = handle_op("signal_scores", &json!({"size":1000,"mime":"text/html"})).unwrap();
    assert!(v["signal"].as_f64().unwrap() > 0.0);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("perceptual-rbf.v1.json");
    assert_eq!(schema(0, "size")["maximum"], json!(1000000000000000i64));
    assert_eq!(schema(0, "keyword_hits")["maximum"], json!(1000000));
    assert_eq!(schema(1, "values")["items"]["type"], json!("number"));
    assert_eq!(schema(3, "epsilon_e")["minimum"], json!(0));
    assert_eq!(schema(3, "epsilon_e")["default"], json!(1.0));
    assert_eq!(schema(3, "bits")["default"], json!(64));
    assert_eq!(schema(4, "b")["items"]["type"], json!("number"));
    assert_eq!(schema(5, "x")["minItems"], json!(1));
    assert_eq!(schema(5, "ridge")["default"], json!(1e-9));
    assert_eq!(schema(7, "max_distance")["default"], json!(4));
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(br#"{"op":"phash","input":{"values":[1,2]}}"#, "phash");
}
#[test]
fn mime_canonical_identity_wave117() {
    for mime in [
        " text/html",
        "text/html ",
        "text\u{202e}/html",
        "text\u{200b}/html",
    ] {
        assert!(
            handle_op("signal_scores", &json!({"size":10,"mime":mime})).is_err(),
            "{mime:?}"
        );
    }
    assert!(handle_op("signal_scores", &json!({"size":10,"mime":"text/html"})).is_ok());
}
#[test]
fn solve_mixed_scale_diagonal_wave117() {
    // Global-scale pivot threshold called diag(1,1e-13) singular.
    let v = handle_op(
        "solve_linear",
        &json!({"A":[[1.0,0.0],[0.0,1e-13]],
        "b":[1.0,1e-13]}),
    )
    .unwrap();
    assert_eq!(v["x"], json!([1.0, 1.0]), "{v}");
    assert!(handle_op("solve_linear", &json!({"A":[[1,2],[2,4]],"b":[3,6]})).is_err());
}
#[test]
fn kernel_tiny_epsilon_huge_distance_and_bits_wave117() {
    // epsilon_e*eu underflowed to 0; true exponent ~5e292, kernel is 0.
    let v = handle_op(
        "kernel",
        &json!({"xs":[[0.0],[1e308]],"hs":[0,0],
        "epsilon_e":5e-324,"epsilon_h":0.0}),
    )
    .unwrap();
    assert_eq!(v["kernel"][0][1], json!(0.0), "{v}");
    assert_eq!(v["kernel"][0][0], json!(1.0), "{v}");
    // Hash wider than the declared bit width was accepted.
    assert!(handle_op("kernel", &json!({"xs":[[0.0]],"hs":["2"],"bits":1})).is_err());
    assert!(handle_op("kernel", &json!({"xs":[[0.0]],"hs":["1"],"bits":1})).is_ok());
}
