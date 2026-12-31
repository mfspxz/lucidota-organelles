use ref_state_space::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-state-space"))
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
    let o = handle_op(
        "step",
        &json!({"h":[1],"x":[2],"A":[[0.5]],"B":[[1]],"C":[[3]]}),
    )
    .unwrap();
    assert_eq!(o, json!({"h_new":[2.5],"y":[7.5]}));
    let o = handle_op(
        "sequential",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["Y"], json!([[1.0], [1.5]]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("state-space.v1.json");
    assert_eq!(schema(0, "h")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "A")["items"]["items"]["type"], json!("number"));
    assert_eq!(schema(0, "A")["minItems"], json!(1));
    assert_eq!(
        schema(2, "A_seq")["items"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(schema(4, "tol")["minimum"], json!(0));
    assert_eq!(schema(4, "tol")["default"], json!(1e-9));
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(
        br#"{"op":"step","input":{"h":[1],"x":[2],"A":[[0.5]],"B":[[1]],"C":[[3]]}}"#,
        "step",
    );
}
#[test]
fn tol_zero_exact_duality_passes_wave112() {
    // max_err == tol == 0 was reported passed=false (strict <).
    let o = handle_op(
        "verify_duality",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]],"tol":0}),
    )
    .unwrap();
    assert_eq!(o["max_err"], json!(0.0));
    assert_eq!(o["passed"], json!(true), "{o}");
}
#[test]
fn dot_summation_order_wave112() {
    // Terms 1e16, 100x1, -1e16 summed in input order lose the 100.
    let n = 102usize;
    let mut a = vec![vec![0.0; n]; n];
    a[0][0] = 1e16;
    for v in a[0][1..101].iter_mut() {
        *v = 1.0;
    }
    a[0][101] = -1e16;
    let b = vec![vec![0.0]; n];
    let mut c = vec![vec![0.0; n]];
    c[0][0] = 1.0;
    let o = handle_op("step", &json!({"h":vec![1.0;n],"x":[0],"A":a,"B":b,"C":c})).unwrap();
    assert_eq!(o["h_new"][0], json!(100.0), "{o}");
    assert_eq!(o["y"], json!([100.0]));
}
#[test]
fn seq3_cap_and_parallel_shape_order_wave112() {
    // seq3 converted every matrix before any total cap: 1001 10x10
    // matrices (100100 elements) masked the cap with a dims error.
    let a_seq = vec![vec![vec![0.0; 10]; 10]; 1001];
    let e = handle_op(
        "semiseparable",
        &json!({"A_seq":a_seq,"B_seq":[[[1]]],"C_seq":[[[1]]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    // parallel ran the semiseparable work before checking x_seq shape,
    // so a malformed A_seq masked the x_seq shape error.
    let e = handle_op(
        "parallel",
        &json!({"x_seq":[[1],[1]],"A_seq":[[[1,2]]],"B_seq":[[[1]]],"C_seq":[[[1]]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("x_seq"), "{}", e.message);
}
