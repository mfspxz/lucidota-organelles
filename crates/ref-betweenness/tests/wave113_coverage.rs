use ref_betweenness::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-betweenness"))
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
    let v = handle_op("betweenness", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["scores"], json!([0.0, 1.0, 0.0]));
    let v = handle_op("betweenness", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["scores"], json!([]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("betweenness.v1.json");
    assert_eq!(schema(0, "n")["minimum"], json!(0));
    assert_eq!(schema(0, "n")["maximum"], json!(1000000));
    assert_eq!(schema(0, "edges")["items"]["minItems"], json!(2));
    assert_eq!(schema(0, "edges")["items"]["maxItems"], json!(3));
    assert_eq!(
        schema(0, "edges")["items"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(schema(0, "node_types")["items"]["maximum"], json!(255));
    assert_eq!(schema(0, "node_ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "epsilon")["default"], json!(0.1));
    assert_eq!(schema(0, "delta")["default"], json!(0.1));
    assert_eq!(schema(0, "seed")["default"], json!(24301));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(
        br#"{"op":"betweenness","input":{"n":3,"edges":[[0,1],[1,2]]}}"#,
        "betweenness",
    );
}
#[test]
fn canonical_identity_wave113() {
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_ids":["a\u{202e}b","c"]})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "type_names":["t\u{200b}1"]})
    )
    .is_err());
}
#[test]
fn type_names_consistency_wave113() {
    // node_types beyond the supplied type_names silently named "?".
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,5],"type_names":["only"]})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,1],"type_names":["only"]})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,0],"type_names":["only"]})
    )
    .is_ok());
}
#[test]
fn sigma_path_count_overflow_wave113() {
    // 1101 layers x 2 nodes, complete bipartite between layers: path
    // counts double per layer and sigma overflowed to inf at layer
    // ~1024, zeroing dependency propagation from deep layers.
    // epsilon=10 takes 1 source; seed 103 draws node 0 (layer 0).
    let layers = 1101usize;
    let mut edges: Vec<serde_json::Value> = Vec::new();
    for l in 0..layers - 1 {
        for a in 0..2 {
            for b in 0..2 {
                edges.push(json!([2 * l + a, 2 * (l + 1) + b]));
            }
        }
    }
    let v = handle_op(
        "betweenness",
        &json!({"n": 2 * layers, "edges": edges,
        "epsilon": 10, "seed": 103}),
    )
    .unwrap();
    assert_eq!(v["n_sources"], json!(1));
    let scores: Vec<f64> = serde_json::from_value(v["scores"].clone()).unwrap();
    assert!(scores.iter().all(|s| s.is_finite()));
    let max = scores.iter().cloned().fold(0.0f64, f64::max);
    assert!(max > 900_000.0, "max score {max}");
}
