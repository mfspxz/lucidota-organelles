use ref_bocpd::{handle_op, manifest, robust_sigma};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bocpd"))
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
fn valid_semantics_preserved_wave116() {
    let mut y = vec![0.0; 20];
    y.extend(vec![10.0; 20]);
    let v = handle_op("bocpd", &json!({"series":y})).unwrap();
    assert_eq!(v["n"], json!(40));
    assert!(v["cp_probs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| (0.0..=1.0).contains(&p.as_f64().unwrap())));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("bocpd.v1.json");
    assert_eq!(schema(0, "series")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "series")["minItems"], json!(2));
    assert_eq!(schema(0, "lambda")["minimum"], json!(1));
    assert_eq!(schema(0, "lambda")["default"], json!(50.0));
    assert_eq!(schema(0, "cp_threshold")["default"], json!(0.5));
    assert_eq!(schema(0, "min_gap")["maximum"], json!(1000000));
    assert_eq!(schema(0, "min_gap")["default"], json!(7));
    assert_eq!(schema(0, "max_run")["maximum"], json!(10000));
    assert_eq!(schema(0, "max_run")["default"], json!(500));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(
        br#"{"op":"bocpd","input":{"series":[0.0,0.0,10.0,10.0]}}"#,
        "bocpd",
    );
}
#[test]
fn robust_sigma_tiny_scale_wave116() {
    // Absolute 1e-12 degenerate threshold made sigma 1.0 for a genuinely
    // varying 1e-50-scale series (scaling only kicked in below 1e-100).
    let y: Vec<f64> = (0..20).map(|i| (i % 2) as f64 * 1e-50).collect();
    let s = robust_sigma(&y);
    assert!(s > 0.0 && s < 1e-40, "sigma {s:e}");
    assert_eq!(robust_sigma(&[5.0; 10]), 1.0);
    assert_eq!(robust_sigma(&[1.0]), 1.0);
}
#[test]
fn lambda_exact_and_huge_hazard_wave116() {
    // Integer lambda >2^53 was silently rounded by as_f64.
    assert!(handle_op(
        "bocpd",
        &json!({"series":[0.0,1.0],
        "lambda":9007199254740993u64})
    )
    .is_err());
    // lambda=1e308: 1/lambda underflowed to 0, log hazard -inf, cp_prob
    // exactly 0 instead of ~1e-308.
    let v = handle_op("bocpd", &json!({"series":[0.0,0.0,0.0],"lambda":1e308})).unwrap();
    let p0 = v["cp_probs"][0].as_f64().unwrap();
    assert!(p0 > 0.0 && p0 < 1e-300, "cp0 {p0:e}");
}
#[test]
fn no_candidate_at_index_zero_wave116() {
    // At t=0 there is no prior run to change from, yet lambda near 1
    // emitted a changepoint candidate at index 0.
    let v = handle_op(
        "bocpd",
        &json!({"series":[0.0,0.0,0.0,0.0,0.0],
        "lambda":1.1,"cp_threshold":0.5,"min_gap":0}),
    )
    .unwrap();
    assert!(
        v["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["index"].as_u64().unwrap() > 0),
        "{v}"
    );
}
