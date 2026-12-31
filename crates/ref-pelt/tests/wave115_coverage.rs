use ref_pelt::{handle_op, manifest, robust_sigma};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pelt"))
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
fn valid_semantics_preserved_wave115() {
    let mut y = vec![0.0; 10];
    y.extend(vec![10.0; 10]);
    let v = handle_op("pelt", &json!({"series":y,"penalty":10.0,"min_seg":2})).unwrap();
    assert_eq!(v["changepoints"], json!([10]));
    assert_eq!(v["total_cost"], json!(10.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("pelt.v1.json");
    for c in [0, 1] {
        assert_eq!(schema(c, "series")["items"]["type"], json!("number"));
        assert_eq!(schema(c, "penalty")["minimum"], json!(0));
        assert_eq!(schema(c, "min_seg")["minimum"], json!(1));
        assert_eq!(schema(c, "min_seg")["maximum"], json!(100000));
        assert_eq!(schema(c, "min_seg")["default"], json!(2));
    }
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(
        br#"{"op":"pelt","input":{"series":[0.0,0.0,10.0,10.0],"penalty":1.0}}"#,
        "pelt",
    );
}
#[test]
fn penalty_exact_integer_wave115() {
    // >2^53 integer penalty was silently rounded by as_f64.
    assert!(handle_op(
        "pelt",
        &json!({"series":[0.0,1.0],
        "penalty":9007199254740993u64})
    )
    .is_err());
    assert!(handle_op(
        "pelt",
        &json!({"series":[0.0,1.0],
        "penalty":9007199254740992u64})
    )
    .is_ok());
}
#[test]
fn offset_series_cost_not_cancelled_wave115() {
    // Prefix squares at 1e12 offset cancelled the genuine segment
    // cost to 0, so no changepoint was chosen.
    let mut y = vec![1e12; 10];
    y.extend(vec![1e12 + 10.0; 10]);
    let v = handle_op("pelt", &json!({"series":y,"penalty":100.0,"min_seg":2})).unwrap();
    assert_eq!(v["changepoints"], json!([10]), "{v}");
    assert!(
        (v["total_cost"].as_f64().unwrap() - 100.0).abs() < 1e-6,
        "{v}"
    );
}
#[test]
fn robust_sigma_tiny_scale_wave115() {
    // Absolute 1e-12 degenerate threshold made sigma 1.0 for a
    // genuinely varying 1e-200-scale series.
    let y: Vec<f64> = (0..20).map(|i| (i % 2) as f64 * 1e-200).collect();
    let s = robust_sigma(&y);
    assert!(s > 0.0 && s < 1e-190, "sigma {s:e}");
    assert_eq!(robust_sigma(&[5.0, 5.0, 5.0]), 1.0);
}
