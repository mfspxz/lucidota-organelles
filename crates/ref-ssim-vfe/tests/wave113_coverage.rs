use ref_ssim_vfe::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ssim-vfe"))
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
    let v = handle_op("ssim", &json!({"x":[0,10,20,30],"y":[0,10,20,40]})).unwrap();
    assert!((v["ssim"].as_f64().unwrap() - 0.9423090815822134).abs() < 1e-12);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[1],"sigma_q":[2],
        "mu_p":[0],"sigma_p":[1]}),
    )
    .unwrap();
    assert!((v["kl"].as_f64().unwrap() - 1.3068528194400546).abs() < 1e-12);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("ssim-vfe.v1.json");
    assert_eq!(schema(0, "x")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "dynamic_range")["default"], json!(255));
    assert_eq!(schema(0, "k1")["default"], json!(0.01));
    assert_eq!(schema(0, "k2")["default"], json!(0.03));
    assert_eq!(schema(3, "A")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(3, "eta")["default"], json!(0.1));
    assert_eq!(schema(5, "eta")["default"], json!(0.05));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(br#"{"op":"ssim","input":{"x":[1],"y":[1]}}"#, "ssim");
}
#[test]
fn kl_summation_order_wave113() {
    // First term ~2^55, then 100 terms of 1: input-order summation
    // lost the 100 (ulp at 2^55 is 4).
    let mut mu_q = vec![0.0];
    mu_q.extend(vec![std::f64::consts::SQRT_2; 100]);
    let mut sigma_q = vec![268435456.0];
    sigma_q.extend(vec![1.0; 100]);
    let v = handle_op(
        "kl",
        &json!({"mu_q": mu_q, "sigma_q": sigma_q,
        "mu_p": vec![0.0; 101], "sigma_p": vec![1.0; 101]}),
    )
    .unwrap();
    let got = v["kl"].as_f64().unwrap();
    assert!(got > 2.0f64.powi(55) + 50.0, "{got}");
}
#[test]
fn belief_update_overflow_wave113() {
    // A@mu overflowed termwise (inf + -inf = NaN) although pred is 0.
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[1,-1],"obs":[1],
        "A":[[1e308,1e308]],"sigma_obs":[1],"eta":0.1}),
    )
    .unwrap();
    for got in v["mu_q_new"].as_array().unwrap() {
        let got = got.as_f64().unwrap();
        assert!((got / 1e307 - 1.0).abs() < 1e-12, "{got}");
    }
    // (o-p)/sigma^2 underflowed sigma^2 to 0 although the sequential
    // quotient is 1e200.
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[1e-200],
        "A":[[1]],"sigma_obs":[1e-200],"eta":0.1}),
    )
    .unwrap();
    let got = v["mu_q_new"][0].as_f64().unwrap();
    assert!((got / 1e199 - 1.0).abs() < 1e-12, "{got}");
}
#[test]
fn hybrid_route_node_budget_wave113() {
    // Route budget counted chars only: a 2M-node numeric array was
    // cloned and echoed under the char budget.
    let route = json!({"text":"hi","blob": vec![0; 2_000_000]});
    let e = handle_op("hybrid", &json!({"packet":{"text":"hi"},"route":route})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
