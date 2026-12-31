use ref_hits::{handle_op, manifest, step, Graph};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hits"))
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
    let missing = format!(r#"{{"op":"{op}"}}"#);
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
fn valid_semantics_preserved_wave109() {
    let o = handle_op("rank", &json!({"edges":[["a","d"],["b","d"],["c","d"]]})).unwrap();
    assert_eq!(o["converged"], json!(true));
    assert_eq!(o["nodes"][0]["node"], json!("d"));
    assert!((o["nodes"][0]["authority"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    let o = handle_op("step", &json!({"edges":[["a","b"]],"hub":{"a":1}})).unwrap();
    assert_eq!(o["authority"]["b"], json!(1.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("hits.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["nodes"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["nodes"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["tol"]["default"],
        json!(1e-12)
    );
    assert_eq!(
        c[0].input_schema["properties"]["max_iter"]["default"],
        json!(1000)
    );
    assert_eq!(
        c[1].input_schema["properties"]["hub"]["additionalProperties"]["type"],
        json!("number")
    );
    assert_eq!(
        c[1].input_schema["properties"]["hub"]["additionalProperties"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(br#"{"op":"rank","input":{"edges":[["a","b"]]}}"#, "rank");
}
#[test]
fn identity_lookalikes_wave109() {
    // Node ids rejected control/padding but not bidi/invisible lookalikes,
    // which then ranked as distinct nodes.
    assert!(handle_op("rank", &json!({"edges":[["a\u{202e}","b"]]})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b\u{200b}"]]})).is_err());
    assert!(handle_op(
        "rank",
        &json!({"edges":[["a","b"]],"nodes":["a","b","c\u{2060}"]})
    )
    .is_err());
    assert!(handle_op("step", &json!({"edges":[["a","b"]],"hub":{"a\u{feff}":1}})).is_err());
}
#[test]
fn total_text_budget_wave109() {
    // Per-id 4096 cap but no total: 3000 edges x 2 x 4096 chars cloned into
    // pair/node sets before any budget decision.
    let edges: Vec<serde_json::Value> = (0..3000)
        .map(|i| {
            json!([
                format!("{i:04}{}", "x".repeat(4092)),
                format!("{i:04}{}", "y".repeat(4092))
            ])
        })
        .collect();
    assert!(handle_op("rank", &json!({"edges":edges})).is_err());
    let nodes: Vec<String> = (0..3000)
        .map(|i| format!("{i:04}{}", "z".repeat(4092)))
        .collect();
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"nodes":nodes})).is_err());
}
#[test]
fn direct_step_guards_wave109() {
    // Direct Graph construction bypassed parse_graph caps/dedup: duplicate
    // edges counted twice, duplicate node names, oversized graphs.
    let g = Graph {
        nodes: vec!["a".into(), "b".into()],
        edges: vec![(0, 1), (0, 1)],
        dupes: 0,
    };
    assert!(step(&g, &[1.0, 0.0]).is_err());
    let g = Graph {
        nodes: vec!["a".into(), "a".into()],
        edges: vec![(0, 1)],
        dupes: 0,
    };
    assert!(step(&g, &[1.0, 0.0]).is_err());
    let g = Graph {
        nodes: (0..100_001).map(|i| format!("n{i}")).collect(),
        edges: vec![(0, 1)],
        dupes: 0,
    };
    let hub = vec![0.0; 100_001];
    assert!(step(&g, &hub).is_err());
}
