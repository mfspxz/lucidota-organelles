use ref_dendritic::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-dendritic"))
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
    let v = handle_op("simulate", &json!({"node_order":["a"],"T":0.0})).unwrap();
    assert_eq!(v["n_steps"], json!(0));
    let v = handle_op("build_linear", &json!({"n_compartments":2})).unwrap();
    assert_eq!(v["adj"]["0"], json!([[1, 0.1]]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("dendritic.v1.json");
    for p in ["m", "h", "n"] {
        assert_eq!(schema(0, p)["minimum"], json!(0), "{p}");
        assert_eq!(schema(0, p)["maximum"], json!(1), "{p}");
    }
    assert_eq!(schema(0, "g_Na")["minimum"], json!(0));
    assert_eq!(schema(0, "g_Na")["default"], json!(120.0));
    assert_eq!(schema(2, "gating")["additionalProperties"], json!(false));
    assert_eq!(schema(2, "gating")["required"], json!(["m", "h", "n"]));
    assert_eq!(schema(2, "adj_V")["items"]["minItems"], json!(2));
    assert_eq!(schema(2, "adj_V")["items"]["maxItems"], json!(2));
    assert_eq!(schema(2, "dt")["default"], json!(0.025));
    assert_eq!(schema(3, "node_order")["items"]["type"], json!("string"));
    assert_eq!(schema(3, "node_order")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(3, "node_order")["minItems"], json!(1));
    assert_eq!(schema(4, "g_axial")["minimum"], json!(0));
    assert_eq!(schema(4, "g_axial")["default"], json!(0.1));
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(br#"{"op":"gates","input":{"V":-65.0}}"#, "gates");
}
#[test]
fn canonical_identity_wave115() {
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op("simulate", &json!({"node_order":[id],"T":0.0})).is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn simulate_adjacency_symmetric_wave115() {
    // Axial coupling is physical/symmetric (build_linear emits both
    // directions); a one-way or mismatched conductance was silently
    // accepted, coupling only one compartment.
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a","b"],
        "adj":{"a":[["b",0.1]],"b":[]},"T":0.0})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a","b"],
        "adj":{"a":[["b",0.1]],"b":[["a",0.2]]},"T":0.0})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a","b"],
        "adj":{"a":[["b",0.1]],"b":[["a",0.1]]},"T":0.0})
    )
    .is_ok());
}
#[test]
fn simulate_step_count_rounding_wave115() {
    // 0.3/0.1 = 2.999... in f64 truncated to 2 steps.
    let v = handle_op("simulate", &json!({"node_order":["a"],"dt":0.1,"T":0.3})).unwrap();
    assert_eq!(v["n_steps"], json!(3));
    assert_eq!(v["V_traces"]["a"].as_array().unwrap().len(), 4);
}
