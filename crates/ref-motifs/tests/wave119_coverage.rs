use ref_motifs::{
    broker_stats, handle_op, manifest, motif_time_window, vf2_match, Graph, NodeMeta, Pattern,
    PatternNode,
};
use serde_json::json;
use std::collections::HashMap;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-motifs"))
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
fn schema(op: &str, prop: &str) -> serde_json::Value {
    manifest()
        .contracts
        .iter()
        .find(|c| c.op == op)
        .unwrap()
        .input_schema["properties"][prop]
        .clone()
}
fn tri() -> serde_json::Value {
    json!({"n": 4, "edges": [[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]]})
}

#[test]
fn valid_semantics_preserved_wave119() {
    let r = handle_op("triangle", &tri()).unwrap();
    assert_eq!(r["count"], json!(4));
    assert_eq!(r["vf2_truncated"], json!(false));
    let r = handle_op("star3", &tri()).unwrap();
    assert_eq!(r["count"], json!(4));
}

#[test]
fn manifest_file_and_schema_bounds_wave119() {
    let path = format!("{}/manifests/motifs.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    assert_eq!(schema("triangle", "edges")["items"]["type"], json!("array"));
    assert_eq!(schema("triangle", "edges")["items"]["minItems"], json!(2));
    assert_eq!(schema("triangle", "edges")["items"]["maxItems"], json!(3));
    assert_eq!(
        schema("triangle", "node_types")["items"]["maximum"],
        json!(255)
    );
    assert_eq!(
        schema("triangle", "node_ids")["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(schema("triangle", "type_names")["minItems"], json!(1));
    assert_eq!(
        schema("time_window", "timestamps")["items"]["minItems"],
        json!(3)
    );
    assert_eq!(
        schema("time_window", "timestamps")["items"]["maxItems"],
        json!(3)
    );
    assert_eq!(schema("broker_stats", "top_n")["default"], json!(10));
    assert_eq!(schema("triangle", "sample_cap")["default"], json!(20));
}

#[test]
fn binary_surface_bounded_wave119() {
    let valid = br#"{"op":"triangle","input":{"n":1,"edges":[]}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"triangle"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(!run_bin(&["--bogus"], valid).0, "unknown CLI arg ignored");
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid).0, "valid envelope refused");
}

#[test]
fn identity_invisibles_rejected_wave119() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        let mut i = tri();
        i["node_ids"] = json!([bad, "b", "c", "d"]);
        assert!(
            handle_op("triangle", &i).is_err(),
            "node_id {bad:?} accepted"
        );
        let mut i = tri();
        i["type_names"] = json!([bad]);
        assert!(
            handle_op("triangle", &i).is_err(),
            "type_name {bad:?} accepted"
        );
        let i = json!({"n": 1, "edges": [], "timestamps": [[0, bad, 0]]});
        assert!(
            handle_op("time_window", &i).is_err(),
            "timestamp kind {bad:?} accepted"
        );
    }
}

#[test]
fn vf2_self_edge_and_exact_cap_wave119() {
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
    assert_eq!(
        vf2_match(&g, &p, 10, 10).count,
        0,
        "self-edge pattern matched"
    );
    let p = Pattern {
        nodes: vec![node()],
        edges: vec![],
        non_edges: vec![(0, 0)],
        monotone: false,
    };
    assert_eq!(
        vf2_match(&g, &p, 10, 10).count,
        0,
        "self non-edge pattern matched"
    );
    // Exactly cap matches is exact, not truncated; cap-1 truncates.
    let g = Graph {
        nodes: (0..4)
            .map(|i| NodeMeta {
                id: i.to_string(),
                graph: 0,
                type_id: 0,
                status: String::new(),
            })
            .collect(),
        type_names: vec!["?".into()],
        edges: vec![
            (0, 1, 0),
            (0, 2, 0),
            (0, 3, 0),
            (1, 2, 0),
            (1, 3, 0),
            (2, 3, 0),
        ],
        und_simple: vec![vec![1, 2, 3], vec![0, 2, 3], vec![0, 1, 3], vec![0, 1, 2]],
        und_typed: vec![
            vec![(1, 0), (2, 0), (3, 0)],
            vec![(0, 0), (2, 0), (3, 0)],
            vec![(0, 0), (1, 0), (3, 0)],
            vec![(0, 0), (1, 0), (2, 0)],
        ],
    };
    let p = Pattern {
        nodes: vec![node(), node(), node()],
        edges: vec![(0, 1, None), (1, 2, None), (0, 2, None)],
        non_edges: vec![],
        monotone: true,
    };
    let r = vf2_match(&g, &p, 4, 10);
    assert_eq!(r.count, 4);
    assert!(!r.truncated, "exact cap reported truncated");
    let r = vf2_match(&g, &p, 3, 10);
    assert_eq!(r.count, 3);
    assert!(r.truncated);
}

#[test]
fn direct_api_robustness_wave119() {
    // Inconsistent direct-API graph must not panic broker_stats.
    let g = Graph {
        nodes: vec![NodeMeta {
            id: "a".into(),
            graph: 0,
            type_id: 0,
            status: String::new(),
        }],
        type_names: vec!["?".into()],
        edges: vec![],
        und_simple: vec![],
        und_typed: vec![],
    };
    let stats = broker_stats(&g, 10);
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].degree, 0);
    // Extreme timestamps must not overflow the window subtraction.
    let g = Graph {
        nodes: (0..3)
            .map(|i| NodeMeta {
                id: i.to_string(),
                graph: 0,
                type_id: if i == 0 { 1 } else { 2 },
                status: String::new(),
            })
            .collect(),
        type_names: vec!["?".into(), "folder".into(), "document".into()],
        edges: vec![(1, 0, 1), (2, 0, 1)],
        und_simple: vec![vec![1, 2], vec![0], vec![0]],
        und_typed: vec![vec![(1, 1), (2, 1)], vec![(0, 1)], vec![(0, 1)]],
    };
    let mut ts: HashMap<u32, Vec<(String, i64)>> = HashMap::new();
    ts.insert(1, vec![("provider_a".into(), i64::MIN)]);
    ts.insert(2, vec![("provider_a".into(), i64::MAX)]);
    let r = motif_time_window(&g, &ts);
    assert_eq!(r.pairs_within_window, 0);
    assert_eq!(r.wedges_with_both_timestamped, 1);
}
