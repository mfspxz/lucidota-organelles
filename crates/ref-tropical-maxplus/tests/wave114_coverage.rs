use ref_tropical_maxplus::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tropical-maxplus"))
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
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1,null],[0,2]],"B":[[3,0],[1,1]],
        "coeffs":[0,1],"x":[2]}),
    )
    .unwrap();
    assert_eq!(v["t_add"], json!([3.0, 0.0, 1.0, 2.0]));
    assert_eq!(v["t_polyval"], json!([3.0]));
    let v = handle_op(
        "linear_regions",
        &json!({"W":[1,-1],"b":[0,0],
        "x_range":[-2,2]}),
    )
    .unwrap();
    assert_eq!(v["breakpoints"], json!([0.0]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave114() {
    manifest_file_current("tropical-maxplus.v1.json");
    assert_eq!(schema(0, "A")["items"]["maxItems"], json!(100000));
    assert_eq!(schema(0, "coeffs")["maxItems"], json!(100000));
    assert_eq!(schema(1, "x")["items"]["type"], json!("number"));
    assert_eq!(schema(1, "layers")["items"]["type"], json!("object"));
    assert_eq!(
        schema(1, "layers")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(1, "layers")["items"]["properties"]["W"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(schema(2, "x_range")["minItems"], json!(2));
    assert_eq!(schema(2, "W")["items"]["type"], json!("number"));
}
#[test]
fn binary_surface_bounded_wave114() {
    binary_bundle(
        br#"{"op":"linear_regions","input":{"W":[1],"b":[0],"x_range":[-1,1]}}"#,
        "linear_regions",
    );
}
#[test]
fn polyval_null_x_wave114() {
    // x=null is -inf; 0 * -inf was NaN and the max fold dropped the
    // constant term: coeffs=[5] at x=-inf is 5, not -inf.
    let v = handle_op(
        "t_ops",
        &json!({"A":[[0]],"B":[[0]],
        "coeffs":[5],"x":[null]}),
    )
    .unwrap();
    assert_eq!(v["t_polyval"], json!([5.0]), "{v}");
}
#[test]
fn polyval_overflow_cancel_wave114() {
    // 2*6e307 overflowed although -1e308 + 2*6e307 = 2e307 is finite.
    let v = handle_op(
        "t_ops",
        &json!({"A":[[0]],"B":[[0]],
        "coeffs":[-1e308,-1e308,-1e308],"x":[6e307]}),
    )
    .unwrap();
    assert!(
        (v["t_polyval"][0].as_f64().unwrap() - 2e307).abs() / 2e307 < 1e-12,
        "{v}"
    );
}
#[test]
fn verify_bound_vacuous_layer_wave114() {
    // Empty W/b layer produced empty output; all() over it made any
    // bound "within" vacuously.
    assert!(handle_op(
        "verify_bound",
        &json!({"layers":[{"W":[],"b":[]}],
        "x_min":0,"x_max":1,"y_bound":-100})
    )
    .is_err());
    assert!(handle_op(
        "verify_bound",
        &json!({"layers":[
        {"W":[[1]],"b":[0]},{"W":[],"b":[]}],
        "x_min":0,"x_max":1,"y_bound":100})
    )
    .is_err());
}
