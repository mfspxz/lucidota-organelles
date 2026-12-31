use ref_kan::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-kan"))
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
    let v = handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":3})).unwrap();
    assert_eq!(v["basis"], json!([[0.0, 0.5, 0.5, 0.0]]));
    let v = handle_op("init_layer", &json!({"n_in":1,"n_out":1})).unwrap();
    assert_eq!(v["grid"], json!([-1.0, -0.5, 0.0, 0.5, 1.0]));
    assert_eq!(v["k"], json!(3));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("kan.v1.json");
    assert_eq!(schema(0, "x")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "grid")["minItems"], json!(2));
    assert_eq!(schema(0, "k")["minimum"], json!(1));
    assert_eq!(schema(0, "k")["maximum"], json!(16));
    assert_eq!(schema(0, "k")["default"], json!(3));
    assert_eq!(
        schema(1, "spline_weights")["items"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        schema(2, "layers")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(schema(3, "n_in")["maximum"], json!(4096));
    assert_eq!(schema(3, "grid_size")["default"], json!(5));
    assert_eq!(schema(3, "grid_range")["maxItems"], json!(2));
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(
        br#"{"op":"basis","input":{"x":[0],"grid":[-1,0,1],"k":3}}"#,
        "basis",
    );
}
#[test]
fn matrix_cap_and_grid_order_wave112() {
    // matrix() converted every entry before the cap, so a mistyped
    // entry in an oversized matrix masked the cap error.
    let x = vec![vec![json!("x")]; 100001];
    let e = handle_op(
        "layer",
        &json!({"x":x,"spline_weights":[[[0,0]]],"grid":[-1,1],"k":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    // Weights were converted before grid validation, masking grid errors.
    let e = handle_op(
        "layer",
        &json!({"x":[[0]],"spline_weights":[[["x"]]],"grid":[1,-1]}),
    )
    .unwrap_err();
    assert!(e.message.contains("grid"), "{}", e.message);
}
#[test]
fn layer_contribution_order_wave112() {
    // Per-input contributions 1e16, 100x1, -1e16 summed in input order
    // lose the 100 (k=1 one-hot basis, weights carry the terms).
    let mut terms = vec![1e16];
    terms.extend(vec![1.0; 100]);
    terms.push(-1e16);
    let w: Vec<Vec<Vec<f64>>> = vec![terms.iter().map(|t| vec![*t]).collect()];
    let v = handle_op(
        "layer",
        &json!({"x":vec![vec![-0.5;102]],"spline_weights":w,"grid":[-1,1],"k":1}),
    )
    .unwrap();
    assert_eq!(v["output"], json!([[100.0]]), "{v}");
}
#[test]
fn init_grid_strict_and_forward_cap_wave112() {
    // Generated grid points collapsed to duplicates at ulp spacing;
    // init_layer emitted a grid its own basis would reject.
    let e = handle_op(
        "init_layer",
        &json!({"n_in":1,"n_out":1,"grid_size":100,
        "grid_range":[1e16,10000000000000002.0]}),
    )
    .unwrap_err();
    assert!(e.message.contains("strictly"), "{}", e.message);
    // forward accepted up to 100000 layers with no total cap.
    let layer = json!({"spline_weights":[[[0]]],"grid":[-1,1],"k":1});
    let layers = vec![layer; 1025];
    let e = handle_op("forward", &json!({"x":[[0]],"layers":layers})).unwrap_err();
    assert!(e.message.contains("layers"), "{}", e.message);
}
