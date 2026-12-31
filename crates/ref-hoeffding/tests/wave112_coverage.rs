use ref_hoeffding::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hoeffding"))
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
    let v = handle_op("bound", &json!({"r":0.5,"n":100})).unwrap();
    assert!(
        (v["epsilon"].as_f64().unwrap() - 0.14194231068887775).abs() < 1e-12,
        "{v}"
    );
    let v = handle_op("gini_coefficient", &json!({"values":[1,2,3,4]})).unwrap();
    assert!(
        (v["gini_coefficient"].as_f64().unwrap() - 0.25).abs() < 1e-12,
        "{v}"
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("hoeffding.v1.json");
    assert_eq!(schema(0, "n")["type"], json!("integer"));
    assert_eq!(schema(0, "n")["minimum"], json!(1));
    assert_eq!(schema(0, "n")["maximum"], json!(9007199254740992u64));
    assert_eq!(schema(0, "delta")["default"], json!(1e-7));
    assert_eq!(schema(1, "tie_threshold")["default"], json!(0.05));
    assert_eq!(schema(2, "values")["items"]["type"], json!("number"));
    assert_eq!(schema(3, "labels")["items"]["type"], json!("integer"));
    assert_eq!(
        schema(6, "examples")["items"]["properties"]["label"]["type"],
        json!("integer")
    );
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(br#"{"op":"bound","input":{"r":0.5,"n":100}}"#, "bound");
}
#[test]
fn delta_log_extremes_wave112() {
    // ln(1/delta) overflowed for subnormal delta (epsilon finite) and
    // lost ~40% near delta=1 (1/delta rounds before ln).
    let v = handle_op("bound", &json!({"r":1,"n":100,"delta":1e-320})).unwrap();
    assert!(
        (v["epsilon"].as_f64().unwrap() - 1.919410379375622).abs() < 1e-12,
        "{v}"
    );
    let v = handle_op("bound", &json!({"r":1,"n":1,"delta":0.9999999999999999})).unwrap();
    let eps = v["epsilon"].as_f64().unwrap();
    assert!(eps > 6e-9 && eps < 9e-9, "{eps}");
}
#[test]
fn r_underflow_and_hybrid_empty_epsilon_wave112() {
    // r^2 underflowed to 0, reporting epsilon=0 for r=1e-200.
    let v = handle_op("bound", &json!({"r":1e-200,"n":100})).unwrap();
    let eps = v["epsilon"].as_f64().unwrap();
    assert!(
        eps > 0.0 && (eps / 2.8388462137775548e-201 - 1.0).abs() < 1e-9,
        "{eps}"
    );
    // Empty hybrid reported epsilon=0 although the bound is positive.
    let v = handle_op("hybrid", &json!({"gains":[],"n":100})).unwrap();
    assert_eq!(v["reason"], "no_candidates");
    assert!(
        (v["epsilon"].as_f64().unwrap() - 0.14194231068887775).abs() < 1e-12,
        "{v}"
    );
}
#[test]
fn n_exact_and_feature_identity_wave112() {
    // n beyond 2^53 silently rounded through f64 while echoing exact.
    assert!(handle_op("bound", &json!({"r":0.5,"n":9007199254740993u64})).is_err());
    assert!(handle_op("hybrid", &json!({"gains":[0.1],"n":9007199254740993u64})).is_err());
    // Bidi/invisible lookalikes were accepted as feature identities.
    for bad in ["f\u{202e}", "f\u{feff}", "f\u{200b}"] {
        let ex = json!([{"label":0,"features":{bad:0}},{"label":1,"features":{bad:1}}]);
        assert!(
            handle_op("streaming", &json!({"examples":ex})).is_err(),
            "{bad:?}"
        );
    }
}
