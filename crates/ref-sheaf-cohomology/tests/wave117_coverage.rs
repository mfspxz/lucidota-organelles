use ref_sheaf_cohomology::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-sheaf-cohomology"))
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

fn custom() -> serde_json::Value {
    json!({"node_dims":{"a":1,"b":1},"edges":[["a","b"]],
        "restrictions":[{"edge":["a","b"],"src_map":[[1.0]],"dst_map":[[1.0]]}]})
}
#[test]
fn valid_semantics_preserved_wave117() {
    let v = handle_op("coboundary", &custom()).unwrap();
    assert_eq!(v["delta"], json!([[-1.0, 1.0]]));
    let v = handle_op("identity", &json!({"dim":1,"adj":{"a":["b"],"b":["a"]}})).unwrap();
    assert_eq!(v["edges"], json!([["a", "b"]]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("sheaf-cohomology.v1.json");
    assert_eq!(schema(0, "nodes")["items"]["maxLength"], json!(4096));
    assert_eq!(
        schema(0, "node_dims")["additionalProperties"]["type"],
        json!("integer")
    );
    assert_eq!(
        schema(0, "node_dims")["additionalProperties"]["maximum"],
        json!(100000)
    );
    assert_eq!(schema(0, "edges")["items"]["type"], json!("array"));
    assert_eq!(
        schema(0, "restrictions")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(0, "restrictions")["items"]["required"],
        json!(["edge", "src_map", "dst_map"])
    );
    assert_eq!(
        schema(1, "sections")["additionalProperties"]["type"],
        json!("array")
    );
    assert_eq!(schema(2, "tol")["default"], json!(1e-9));
    assert_eq!(
        schema(3, "adj")["additionalProperties"]["items"]["type"],
        json!("string")
    );
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(
        br#"{"op":"identity","input":{"dim":1,"adj":{"a":[]}}}"#,
        "identity",
    );
}
#[test]
fn node_canonical_identity_wave117() {
    for bad in ["a\u{202e}", "a\u{200b}b", "a\u{feff}"] {
        let mut i = custom();
        i["node_dims"] = json!({bad:1,"b":1});
        i["edges"] = json!([[bad, "b"]]);
        i["restrictions"] = json!([{"edge":[bad,"b"],"src_map":[[1.0]],"dst_map":[[1.0]]}]);
        assert!(handle_op("coboundary", &i).is_err(), "{bad:?}");
    }
    assert!(handle_op(
        "identity",
        &json!({"dim":1,"adj":{"a\u{202e}":["b"],"b":["a\u{202e}"]}})
    )
    .is_err());
}
#[test]
fn node_dims_required_not_vacuous_wave117() {
    // Required by schema, but missing node_dims yielded an empty sheaf.
    assert!(handle_op("coboundary", &json!({"edges":[],"restrictions":[]})).is_err());
    assert!(handle_op("residual", &json!({"edges":[],"restrictions":[]})).is_err());
    assert!(handle_op("inconsistency", &json!({"edges":[],"restrictions":[]})).is_err());
    assert!(handle_op("coboundary", &custom()).is_ok());
}
#[test]
fn identity_adjacency_symmetric_unique_wave117() {
    // Duplicate neighbours and one-way adjacency were silently unioned.
    assert!(handle_op(
        "identity",
        &json!({"dim":1,"adj":{"a":["b","b"],"b":["a"]}})
    )
    .is_err());
    assert!(handle_op("identity", &json!({"dim":1,"adj":{"a":["b"],"b":[]}})).is_err());
    assert!(handle_op("identity", &json!({"dim":1,"adj":{"a":["b"],"b":["a"]}})).is_ok());
}
