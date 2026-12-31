use ref_vf2::{handle_op, manifest, vf2_match, Graph, NodeMeta, Pattern, PatternNode};
use serde_json::json;
fn tri() -> serde_json::Value {
    json!({"n":4,"edges":[[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]],
     "pattern":{"nodes":[{},{},{}],"edges":[[0,1],[1,2],[0,2]],"monotone":true}})
}
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op("match", &tri()).unwrap();
    assert_eq!(r["count"], json!(4));
    assert_eq!(r["truncated"], json!(false));
    let mut i = tri();
    i["edges"] = json!([[0, 1], [1, 0], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]);
    assert_eq!(handle_op("match", &i).unwrap()["count"], json!(4));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("vf2.v1.json");
    assert_eq!(schema(0, "edges")["items"]["type"], json!("array"));
    assert_eq!(schema(0, "edges")["items"]["minItems"], json!(2));
    assert_eq!(schema(0, "edges")["items"]["maxItems"], json!(3));
    assert_eq!(schema(0, "node_types")["items"]["maximum"], json!(255));
    assert_eq!(schema(0, "node_ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "type_names")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "pattern")["additionalProperties"], json!(false));
    assert_eq!(schema(0, "pattern")["required"], json!(["nodes"]));
    assert_eq!(
        schema(0, "pattern")["properties"]["nodes"]["minItems"],
        json!(1)
    );
    assert_eq!(
        schema(0, "pattern")["properties"]["nodes"]["maxItems"],
        json!(16)
    );
    assert_eq!(
        schema(0, "pattern")["properties"]["nodes"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(schema(0, "cap")["default"], json!(100000));
    assert_eq!(schema(0, "sample_cap")["default"], json!(10));
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(
        br#"{"op":"match","input":{"n":1,"edges":[],"pattern":{"nodes":[{}]}}}"#,
        "match",
    );
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b", "a\u{2060}b"] {
        let mut i = tri();
        i["node_ids"] = json!([bad, "b", "c", "d"]);
        assert!(handle_op("match", &i).is_err(), "node_id {bad:?} accepted");
        let mut i = tri();
        i["type_names"] = json!([bad]);
        assert!(
            handle_op("match", &i).is_err(),
            "type_name {bad:?} accepted"
        );
    }
}
#[test]
fn direct_self_edge_pattern_matches_nothing_wave118() {
    // Direct API: a pattern self-edge (or self non-edge) was silently
    // ignored because the node is unmapped when feasibility is checked;
    // a target without self-loops can never satisfy it.
    let g = Graph {
        nodes: (0..2)
            .map(|i| NodeMeta {
                id: i.to_string(),
                graph: 0,
                type_id: 0,
                status: String::new(),
            })
            .collect(),
        type_names: vec!["?".into()],
        edges: vec![],
        und_simple: vec![vec![], vec![]],
        und_typed: vec![vec![], vec![]],
    };
    let node = || PatternNode {
        types: None,
        min_degree: None,
    };
    let p = Pattern {
        nodes: vec![node()],
        edges: vec![(0, 0, None)],
        non_edges: vec![],
        monotone: false,
    };
    assert_eq!(vf2_match(&g, &p, 10, 10).count, 0);
    let p = Pattern {
        nodes: vec![node()],
        edges: vec![],
        non_edges: vec![(0, 0)],
        monotone: false,
    };
    assert_eq!(vf2_match(&g, &p, 10, 10).count, 0);
}
#[test]
fn exact_cap_is_not_truncated_wave118() {
    // Exactly cap matches exist: count is exact, not a lower bound, so
    // truncated must be false; cap-1 really does truncate.
    let mut i = tri();
    i["cap"] = json!(4);
    let r = handle_op("match", &i).unwrap();
    assert_eq!(r["count"], json!(4));
    assert_eq!(r["truncated"], json!(false), "{r}");
    let mut i = tri();
    i["cap"] = json!(3);
    let r = handle_op("match", &i).unwrap();
    assert_eq!(r["count"], json!(3));
    assert_eq!(r["truncated"], json!(true));
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-vf2"))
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
