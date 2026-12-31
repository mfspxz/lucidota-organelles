use ref_vfe::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-vfe"))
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
    let o = handle_op("kl", &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1})).unwrap();
    assert_eq!(o["kl"], json!(0.0));
    let o = handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[1,2],"A":[[1,0],[0,1]],"sigma_obs":1,"eta":0.1}),
    )
    .unwrap();
    assert_eq!(o["mu_q_new"], json!([0.1, 0.2]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("vfe.v1.json");
    assert_eq!(schema(2, "A")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(2, "eta")["default"], json!(0.1));
    assert_eq!(schema(3, "eta_belief")["default"], json!(0.1));
    assert_eq!(schema(3, "eta_action")["default"], json!(0.05));
    assert_eq!(
        schema(4, "predictions")["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(schema(4, "precisions")["items"]["minimum"], json!(0));
    assert!(schema(0, "mu_q")["description"]
        .as_str()
        .unwrap()
        .contains("broadcast"));
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(
        br#"{"op":"kl","input":{"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1}}"#,
        "kl",
    );
}
#[test]
fn kl_summation_order_wave112() {
    // KL terms 2^55 then 100x1 summed in input order lose the 100.
    let mut mu = vec![268435456.0];
    mu.extend(vec![std::f64::consts::SQRT_2; 100]);
    let o = handle_op("kl", &json!({"mu_q":mu,"sigma_q":1,"mu_p":0,"sigma_p":1})).unwrap();
    assert!(
        o["kl"].as_f64().unwrap() > 36028797018963968.0 + 50.0,
        "{o}"
    );
}
#[test]
fn belief_weighted_and_matvec_scaled_wave112() {
    // sigma_obs^2 underflowed to 0: (o-p)/sigma^2 = inf although the
    // sequential quotient is finite (1e200).
    let o = handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[1e-200],"A":[[1]],"sigma_obs":1e-200,"eta":0.1}),
    )
    .unwrap();
    let v = o["mu_q_new"].as_f64().unwrap();
    assert!((v / 1e199 - 1.0).abs() < 1e-9, "{o}");
    // A@mu overflowed termwise (inf + -inf = NaN) although pred is 0.
    let o = handle_op(
        "belief_update",
        &json!({"mu_q":[2,-2],"obs":[0],"A":[[1e308,1e308]],"sigma_obs":1,"eta":0.1}),
    )
    .unwrap();
    assert_eq!(o["mu_q_new"], json!([2.0, -2.0]), "{o}");
}
#[test]
fn active_sigma_overflow_and_precision_diff_wave112() {
    // sigma_p = sigma_q*10 overflowed to inf for sigma_q=1e308 although
    // KL(q||p) with sigma_p=10*sigma_q is the constant ln10-0.495.
    let o = handle_op(
        "active_inference",
        &json!({"mu_q":0,"sigma_q":1e308,"obs":0,
        "A":[[1]],"sigma_obs":1,"obs_plus":1,"obs_minus":-1}),
    )
    .unwrap();
    assert!(
        (o["free_energy"].as_f64().unwrap() - 2.7265236261987185).abs() < 1e-9,
        "{o}"
    );
    assert_eq!(o["action"], json!(0.0));
    // (obs-pred) overflowed before precision scaling: genuine error 2.
    let o = handle_op(
        "precision_weighted",
        &json!({"predictions":[[-1e308]],
        "obs_list":[[1e308]],"precisions":[1e-308]}),
    )
    .unwrap();
    assert!(
        (o["errors"][0][0].as_f64().unwrap() - 2.0).abs() < 1e-12,
        "{o}"
    );
}
