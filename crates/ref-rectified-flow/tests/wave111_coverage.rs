use ref_rectified_flow::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rectified-flow"))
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
fn valid_semantics_preserved_wave111() {
    let o = handle_op(
        "interpolant",
        &json!({"x0": [[0, 2], [10, 20]], "x1": [[2, 4], [20, 40]], "t": [0.25, 0.5]}),
    )
    .unwrap();
    assert_eq!(o["x_t"], json!([[0.5, 2.5], [15.0, 30.0]]));
    let o = handle_op("straightness", &json!({"trajectory": [[0, 0], [3, 4]]})).unwrap();
    assert_eq!(o["straightness"], json!(1.0));
    let o = handle_op("loss", &json!({"v_pred": [[0]], "x0": [[0]], "x1": [[1]]})).unwrap();
    assert_eq!(o["loss"], json!(1.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("rectified-flow.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["x0"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[0].input_schema["properties"]["t"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[3].input_schema["properties"]["steps"]["default"],
        json!(10)
    );
    assert_eq!(c[3].input_schema["properties"]["x0"]["minItems"], json!(1));
    assert_eq!(
        c[5].input_schema["properties"]["trajectory"]["minItems"],
        json!(2)
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(
        br#"{"op":"target","input":{"x0":[[0]],"x1":[[1]]}}"#,
        "target",
    );
}
#[test]
fn loss_tiny_and_overflow_diff_wave111() {
    // Squared terms summed in input order lost 100 genuine 1.0 terms
    // against 1e16.
    let mut vp = vec![1e8];
    vp.extend(vec![1.0; 100]);
    let zeros = vec![0.0; 101];
    let o = handle_op(
        "loss",
        &json!({"v_pred": [vp], "x0": [zeros.clone()], "x1": [zeros]}),
    )
    .unwrap();
    let want = (1e16 + 100.0) / 101.0;
    assert!(
        (o["loss"].as_f64().unwrap() - want).abs() < 0.1,
        "{o} vs {want}"
    );
}
#[test]
fn straightness_single_point_vacuous_wave111() {
    // One point has no segments and no chord; straightness 1.0 was
    // reported vacuously.
    assert!(handle_op("straightness", &json!({"trajectory": [[0, 0]]})).is_err());
}
#[test]
fn euler_velocity_tiny_terms_wave111() {
    // A-row products summed in input order: 100 genuine 1.0 terms were
    // rounded away against 1e16 (ulp 2).
    let dim = 101;
    let mut row = vec![1e16];
    row.extend(vec![1.0; 100]);
    let mut a = vec![row];
    a.extend((1..dim).map(|_| vec![0.0; dim]));
    let o = handle_op("euler", &json!({"x0": vec![1.0; dim], "A": a, "steps": 1})).unwrap();
    let z0 = o["trajectory"][1][0].as_f64().unwrap();
    assert_eq!(z0, 1e16 + 100.0, "{z0}");
}
