use ref_mistletoe::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mistletoe"))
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

fn star() -> serde_json::Value {
    json!({"nodes":["a","b","c"],"adj":{"a":["c"],"b":["c"],"c":["a","b"]}})
}
#[test]
fn valid_semantics_preserved_wave113() {
    let v = handle_op("pagerank", &star()).unwrap();
    assert!((v["pagerank"]["c"].as_f64().unwrap() - 0.4864866987604733).abs() < 1e-9);
    let v = handle_op("degree", &star()).unwrap();
    assert_eq!(v["degree_centrality"], json!({"a":1,"b":1,"c":2}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("mistletoe.v1.json");
    assert_eq!(schema(0, "nodes")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "nodes")["items"]["maxLength"], json!(4096));
    assert_eq!(
        schema(0, "adj")["additionalProperties"]["items"]["type"],
        json!("string")
    );
    assert_eq!(schema(0, "damping")["default"], json!(0.85));
    assert_eq!(schema(0, "iterations")["default"], json!(100));
    assert_eq!(schema(0, "tolerance")["default"], json!(1e-6));
    assert_eq!(schema(3, "source")["default"], json!("supplied"));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(
        br#"{"op":"degree","input":{"nodes":["a"],"adj":{"a":[]}}}"#,
        "degree",
    );
}
#[test]
fn canonical_identity_wave113() {
    // Bidi/invisible lookalikes passed cap_str (controls only).
    assert!(handle_op("degree", &json!({"nodes":["a\u{202e}b"],"adj":{}})).is_err());
    assert!(handle_op("degree", &json!({"nodes":["a\u{200b}b"],"adj":{}})).is_err());
    let mut g = star();
    g["source"] = json!("src\u{2060}x");
    assert!(handle_op("scores", &g).is_err());
    let mut g = star();
    g["generated_at"] = json!("2026\u{feff}12");
    assert!(handle_op("scores", &g).is_err());
}
#[test]
fn components_undirected_wave113() {
    // Directed BFS made the partition depend on node order: b first
    // split [b],[a] although a-b is an edge.
    let v = handle_op(
        "components",
        &json!({"nodes":["b","a","c"],"adj":{"a":["b"]}}),
    )
    .unwrap();
    assert_eq!(v["connected_components"], json!([["a", "b"], ["c"]]), "{v}");
}
#[test]
fn pagerank_work_cap_counts_id_chars_wave113() {
    // Work cap counted nodes+edges per iteration but each iteration
    // clones every id into a fresh BTreeMap: 100 ids x 4000 chars x
    // 10000 iterations passed the cap.
    let nodes: Vec<String> = (0..100)
        .map(|i| format!("{:04}{}", i, "x".repeat(3996)))
        .collect();
    let e = handle_op(
        "pagerank",
        &json!({"nodes": nodes, "adj": {}, "iterations": 10000, "tolerance": 0}),
    )
    .unwrap_err();
    assert!(e.message.contains("work exceeds"), "{}", e.message);
}
