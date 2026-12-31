use ref_ga_ttt::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ga-ttt"))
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
    let v = handle_op(
        "product",
        &json!({"a":{"n":1,"components":[[[],2.0]]},
        "b":{"n":1,"components":[[[],3.0]]}}),
    )
    .unwrap();
    assert_eq!(v["scalar_a"], json!(2.0));
    assert_eq!(v["geometric"]["components"], json!([[[], 6.0]]));
    let v = handle_op("residency", &json!({})).unwrap();
    assert_eq!(v["decision"], json!("allow"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("ga-ttt.v1.json");
    assert_eq!(schema(0, "a")["additionalProperties"], json!(false));
    assert_eq!(schema(0, "a")["required"], json!(["n", "components"]));
    assert_eq!(schema(0, "a")["properties"]["n"]["maximum"], json!(64));
    assert_eq!(
        schema(0, "a")["properties"]["components"]["maxItems"],
        json!(4096)
    );
    assert_eq!(schema(1, "x")["items"]["type"], json!("number"));
    assert_eq!(schema(1, "x")["minItems"], json!(1));
    assert_eq!(schema(1, "x")["maxItems"], json!(64));
    assert_eq!(schema(2, "eta_w")["default"], json!(0.01));
    assert_eq!(schema(2, "eta_r")["default"], json!(0.001));
    assert_eq!(schema(3, "gpu_total_mb")["default"], json!(4096));
    assert_eq!(schema(4, "include_gpu")["default"], json!(true));
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(br#"{"op":"residency","input":{}}"#, "residency");
}
#[test]
fn nonsquare_forward_rotor_stays_in_dimension_wave117() {
    // Residual has a second component outside Cl(1); the bivector update
    // emitted blade [0,1] inside an n=1 rotor its own parser rejects.
    let v = handle_op(
        "forward",
        &json!({"W":[[0.0],[1.0]],
        "R":{"n":1,"components":[[[],1.0]]},"x":[1.0],
        "eta_w":0.0,"eta_r":0.001}),
    )
    .unwrap();
    assert_eq!(v["R_new"], json!({"n":1,"components":[[[],1.0]]}), "{v}");
}
#[test]
fn duplicate_tiny_components_sum_before_drop_wave117() {
    // Each 9e-16 coef was dropped pre-sum; 20 of them total 1.8e-14,
    // above the 1e-15 clean threshold (single tiny still dropped, pinned).
    let comps: Vec<_> = (0..20).map(|_| json!([[], 9e-16])).collect();
    let v = handle_op(
        "product",
        &json!({"a":{"n":0,"components":comps},
        "b":{"n":0,"components":[[[],1.0]]}}),
    )
    .unwrap();
    let s = v["scalar_a"].as_f64().unwrap();
    assert!((s - 1.8e-14).abs() < 1e-27, "{v}");
}
#[test]
fn matvec_cancellation_not_nan_wave117() {
    // Row dot 1e308*2 + 1e308*(-2) overflowed to inf-inf=NaN; true pred 0.
    let v = handle_op(
        "forward",
        &json!({"W":[[1e308,1e308],[0.0,1.0]],
        "R":{"n":2,"components":[[[],1.0]]},"x":[2.0,-2.0],
        "eta_w":0.0,"eta_r":0.0}),
    )
    .unwrap();
    assert_eq!(v["W_new"], json!([[1e308, 1e308], [0.0, 1.0]]), "{v}");
}
