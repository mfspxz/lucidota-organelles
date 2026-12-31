use ref_tropical_belief::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op(
        "t_ops",
        &json!({"A":[[1.0,null],[0.0,2.0]],"B":[[3.0,1.0],[1.0,1.0]],
        "coeffs":[0.0],"x":[2.0]}),
    )
    .unwrap();
    assert_eq!(r["t_matmul"], json!([[4.0, 2.0], [3.0, 3.0]]));
    let r = handle_op(
        "tree_metrics",
        &json!({"nodes":{"a":[0.0,0.0],"b":[3.0,4.0]},
        "edges":[["a","b"]],"root":"a"}),
    )
    .unwrap();
    assert_eq!(r["dist"]["b"], json!(5.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("tropical-belief.v1.json");
    assert_eq!(schema(0, "A")["items"]["items"], json!({}));
    assert_eq!(schema(0, "coeffs")["items"], json!({}));
    assert_eq!(
        schema(1, "nodes")["additionalProperties"]["minItems"],
        json!(2)
    );
    assert_eq!(
        schema(1, "nodes")["additionalProperties"]["maxItems"],
        json!(2)
    );
    assert_eq!(schema(1, "edges")["items"]["minItems"], json!(2));
    assert_eq!(
        schema(1, "edges")["items"]["items"]["type"],
        json!("string")
    );
    assert_eq!(schema(2, "prior")["items"]["maximum"], json!(1));
    assert_eq!(schema(2, "false_positive")["minimum"], json!(0));
    assert_eq!(schema(2, "false_positive")["maximum"], json!(1));
    assert_eq!(schema(3, "false_pos_log"), json!({}));
    assert_eq!(
        schema(4, "init_log_belief")["additionalProperties"],
        json!({})
    );
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(br#"{"op":"bayes","input":{"prior":[0.5],"likelihood":[0.9],"false_positive":0.1,"log_vals":[0.0]}}"#, "bayes");
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        let nodes = json!({bad: [0.0, 0.0], "b": [1.0, 0.0]});
        let r = handle_op(
            "tree_metrics",
            &json!({"nodes": nodes,
            "edges": [[bad, "b"]], "root": bad}),
        );
        assert!(r.is_err(), "node name {bad:?} accepted");
    }
}
#[test]
fn tree_metrics_rejects_cycle_wave118() {
    // A triangle is not a tree; DFS first-visit distances on a cyclic
    // graph need not be tree distances. edges must be exactly n-1.
    let r = handle_op(
        "tree_metrics",
        &json!({
        "nodes": {"a":[0.0,0.0],"b":[1.0,0.0],"c":[0.0,1.0]},
        "edges": [["a","b"],["b","c"],["a","c"]], "root": "a"}),
    );
    assert!(r.is_err(), "cyclic graph accepted as tree: {r:?}");
}
#[test]
fn bayes_posterior_underflow_wave118() {
    // l*p underflowed to 0 with fp=0, so posterior was reported 0;
    // with no false positives a positive prior/likelihood gives 1.
    let r = handle_op(
        "bayes",
        &json!({"prior":[1e-320],"likelihood":[1e-320],
        "false_positive":0.0,"log_vals":[0.0]}),
    )
    .unwrap();
    assert_eq!(r["posterior"], json!([1.0]), "{r}");
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tropical-belief"))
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
