use ref_diffusion::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-diffusion"))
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
fn valid_semantics_preserved_wave110() {
    let o = handle_op("schedule", &json!({"T":1})).unwrap();
    assert_eq!(o["alpha_bars"], json!([1.0, 1e-9]));
    let o = handle_op("weighting", &json!({"t":1,"alpha_bars":[1.0,0.5,0.0]})).unwrap();
    assert_eq!(o["lambda"], json!(1.0));
    let o = handle_op(
        "add_noise",
        &json!({"x0":[[2.0]],"t_seq":[1],
        "alpha_bars":[1.0,0.25],"epsilon":[[4.0]]}),
    )
    .unwrap();
    assert!((o["x_noisy"][0][0].as_f64().unwrap() - 4.464101615137754).abs() < 1e-12);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("diffusion.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["schedule"]["enum"][0],
        json!("cosine")
    );
    assert_eq!(
        c[0].input_schema["properties"]["schedule"]["default"],
        json!("cosine")
    );
    assert_eq!(
        c[1].input_schema["properties"]["alpha_bars"]["items"]["maximum"],
        json!(1.0)
    );
    assert_eq!(
        c[1].input_schema["properties"]["t_seq"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[4].input_schema["properties"]["clean_prefix"]["default"],
        json!(0)
    );
    assert_eq!(
        c[4].input_schema["properties"]["draws"]["items"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(br#"{"op":"schedule","input":{"T":1}}"#, "schedule");
}
#[test]
fn alpha_monotonic_and_rectangular_wave110() {
    // Increasing alpha_bars (noise shrinking with t) accepted.
    assert!(handle_op("weighting", &json!({"t":1,"alpha_bars":[0.25,0.75]})).is_err());
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[1.0]],"t_seq":[1],
        "alpha_bars":[0.25,0.75],"epsilon":[[0.0]]})
    )
    .is_err());
    // Ragged matrices accepted as if rectangular.
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[1.0,2.0],[3.0]],"t_seq":[0,0],
        "alpha_bars":[1.0],"epsilon":[[0.0,0.0],[0.0]]})
    )
    .is_err());
    assert!(handle_op(
        "loss",
        &json!({"x0":[[1.0,2.0],[3.0]],
        "eps_pred":[[0.0,0.0],[0.0]],"t_seq":[0,0],"alpha_bars":[1.0],
        "epsilon":[[0.0,0.0],[0.0]]})
    )
    .is_err());
}
#[test]
fn loss_small_terms_not_swallowed_wave110() {
    // diffs 1e8 then 100 x 1: naive term order rounded every 1.0 away
    // against 1e16 (spacing 2), losing 100 of genuine loss.
    let mut eps = vec![1e8];
    eps.extend(vec![1.0; 100]);
    let width = eps.len();
    let o = handle_op(
        "loss",
        &json!({"x0":[vec![0.0; width]],
        "eps_pred":[vec![0.0; width]],"t_seq":[0],"alpha_bars":[0.5],
        "epsilon":[eps]}),
    )
    .unwrap();
    // lambda(0.5)=1, true loss 1e16 + 100.
    assert_eq!(o["loss"].as_f64().unwrap(), 10_000_000_000_000_100.0, "{o}");
}
#[test]
fn draws_prescan_and_schedule_kind_cap_wave110() {
    // draws collected in full before the length check.
    let draws: Vec<i64> = vec![0; 200_000];
    let e = handle_op("sample_t", &json!({"N":1,"T":4,"draws":draws})).unwrap_err();
    assert!(e.message.contains("draws length"), "{}", e.message);
    // Oversized schedule name scanned/compared without a length cap
    // (schema already said maxLength 4096).
    let big = "c".repeat(4097);
    let e = handle_op("schedule", &json!({"T":1,"schedule":big})).unwrap_err();
    assert!(e.message.contains("4096"), "{}", e.message);
}
