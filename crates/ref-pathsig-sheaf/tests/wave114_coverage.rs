use ref_pathsig_sheaf::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pathsig-sheaf"))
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
fn valid_semantics_preserved_wave114() {
    let v = handle_op("lead_lag", &json!({"path":[[1,2],[3,4]]})).unwrap();
    assert_eq!(
        v["path"],
        json!([
            [1.0, 2.0, 1.0, 2.0],
            [3.0, 4.0, 1.0, 2.0],
            [3.0, 4.0, 3.0, 4.0]
        ])
    );
    let v = handle_op("signature", &json!({"path":[[0,0],[1,0],[1,1]]})).unwrap();
    assert_eq!(v["level1"], json!([1.0, 1.0]));
    assert_eq!(v["signature_level2"], json!([[0.0, 1.0], [0.0, 0.0]]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave114() {
    manifest_file_current("pathsig-sheaf.v1.json");
    assert_eq!(schema(0, "xi")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "M")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(0, "beta")["default"], json!(1));
    assert_eq!(schema(1, "path")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(5, "node_dims")["items"]["type"], json!("integer"));
    assert_eq!(schema(5, "node_dims")["items"]["minimum"], json!(0));
    assert_eq!(schema(5, "edge")["minItems"], json!(2));
    assert_eq!(schema(5, "edge")["items"]["type"], json!("integer"));
}
#[test]
fn binary_surface_bounded_wave114() {
    binary_bundle(br#"{"op":"lead_lag","input":{"path":[[1]]}}"#, "lead_lag");
}
#[test]
fn compensated_dot_wave114() {
    // Input-order dot lost 100 genuine 1.0 terms between 1e16 and -1e16.
    let mut xi = vec![1e16];
    xi.extend(vec![1.0; 100]);
    xi.push(-1e16);
    let v = handle_op("energy", &json!({"xi":xi,"M":[vec![1.0;102]]})).unwrap();
    assert!((v["lse"].as_f64().unwrap() - 100.0).abs() < 1e-9, "{v}");
}
#[test]
fn update_restriction_overflow_cancel_wave114() {
    // sig0=[1e308,1e308], section=[2]: product overflowed although
    // -1e308 + 2*1e308 = 1e308 is finite.
    let v = handle_op(
        "update_restriction",
        &json!({
        "src_map":[[-1e308],[-1e308]],"dst_map":[[0],[0],[0],[0]],
        "section":[2],"path":[[0],[1e308]]}),
    )
    .unwrap();
    assert_eq!(v["src_map"], json!([[1e308], [1e308]]), "{v}");
}
#[test]
fn update_restriction_transformed_cap_wave114() {
    // One 3000-dim point passed check_path (1*3000*3000<10M) but
    // transformed dim 6000 allocated a 36M-entry level2 before
    // shape validation.
    let path = vec![vec![0.0; 3000]];
    let e = handle_op(
        "update_restriction",
        &json!({
        "src_map":[[0]],"dst_map":[[0]],"section":[1],"path":path}),
    )
    .unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
