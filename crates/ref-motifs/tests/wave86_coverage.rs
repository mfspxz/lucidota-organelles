// Wave86: ref-motifs 13 -> 19. Composition: 1 valid + 5 defect, no guard.
use ref_motifs::{handle_op, manifest, vf2_match, Graph, NodeMeta, Pattern, PatternNode};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let v = handle_op(
        "triangle",
        &json!({"n": 3, "edges": [[0,1],[1,2],[2,0]], "node_ids": ["a","b","c"]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(1));
    // Absent optionals keep defaults; duplicate edges dedup (pre-existing).
    let v = handle_op(
        "triangle",
        &json!({"n": 3, "edges": [[0,1],[1,0],[1,2],[2,0]]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(1));
    let v = handle_op("broker_stats", &json!({"n": 2, "edges": [[0,1]]})).unwrap();
    assert_eq!(v["brokers"].as_array().unwrap().len(), 2);
}

#[test]
fn defect_manifest_schemas_closed_optionals_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    let contracts = m["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 7);
    for c in contracts {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{} {s}", c["op"]);
        let props = s["properties"].as_object().unwrap();
        for f in [
            "n",
            "edges",
            "node_types",
            "node_ids",
            "type_names",
            "sample_cap",
        ] {
            assert!(props.contains_key(f), "{} missing {f}", c["op"]);
        }
        let required: Vec<&str> = s["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(required.contains(&"n") && required.contains(&"edges"));
        match c["op"].as_str().unwrap() {
            "broker_stats" => assert!(props.contains_key("top_n")),
            "time_window" => {
                assert!(props.contains_key("timestamps"));
                assert!(required.contains(&"timestamps"));
            }
            _ => {}
        }
    }
}

#[test]
fn defect_error_echo_bounded() {
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([[0, 1]]));
    obj.insert("x".repeat(100_000), json!(1));
    let e = handle_op("triangle", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(
        e.message.len() < 300,
        "field echo {} chars",
        e.message.len()
    );
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "op echo {} chars", e.message.len());
}

#[test]
fn defect_control_and_total_identity_budgets() {
    assert!(handle_op(
        "triangle",
        &json!({"n": 2, "edges": [[0,1]], "node_ids": ["a\nb", "c"]})
    )
    .is_err());
    assert!(handle_op(
        "triangle",
        &json!({"n": 2, "edges": [[0,1]], "type_names": ["x\ty"]})
    )
    .is_err());
    assert!(handle_op(
        "time_window",
        &json!({"n": 2, "edges": [[0,1]],
                "timestamps": [[0, "provider_\nx", 100]]})
    )
    .is_err());
    // 300 node_ids x 4096 chars: per-id cap passes, total does not.
    let ids: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    assert!(handle_op("triangle", &json!({"n": 300, "edges": [], "node_ids": ids})).is_err());
}

#[test]
fn defect_wedge_counts_distinct_spokes() {
    // One document linked to one folder by BOTH listed_in(1) and parent(2):
    // spokes were counted per typed edge, so C(2,2)=1 phantom wedge.
    let base = |edges: serde_json::Value, n: u64| {
        let types: Vec<u64> = [0, 1, 1][..n as usize].to_vec();
        json!({"n": n, "edges": edges,
               "node_types": types,
               "type_names": ["folder", "document"]})
    };
    let v = handle_op("common_neighbor", &base(json!([[1, 0, 1], [1, 0, 2]]), 2)).unwrap();
    assert_eq!(v["count"], json!(0), "{v}");
    assert_eq!(v["vf2_count"], json!(0));
    // Two documents, each double-linked: exactly one wedge, not C(4,2)=6.
    let v = handle_op(
        "common_neighbor",
        &base(json!([[1, 0, 1], [1, 0, 2], [2, 0, 1], [2, 0, 2]]), 3),
    )
    .unwrap();
    assert_eq!(v["count"], json!(1), "{v}");
}

#[test]
fn defect_direct_api_totality() {
    let g = Graph {
        nodes: vec![NodeMeta {
            id: "a".into(),
            graph: 0,
            type_id: 0,
            status: String::new(),
        }],
        type_names: vec!["t".into()],
        edges: vec![],
        und_simple: vec![vec![]],
        und_typed: vec![vec![]],
    };
    // Out-of-range accessors panicked.
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
    let any = || PatternNode {
        types: None,
        min_degree: None,
    };
    // cap=0 counted one match before noticing the cap.
    let pat = Pattern {
        nodes: vec![any()],
        edges: vec![],
        non_edges: vec![],
        monotone: false,
    };
    let r = vf2_match(&g, &pat, 0, 10);
    assert_eq!(r.count, 0);
    assert!(r.truncated);
    // Pattern edge naming a nonexistent pattern node panicked.
    let pat = Pattern {
        nodes: vec![any(), any()],
        edges: vec![(0, 99, None)],
        non_edges: vec![(0, 98)],
        monotone: false,
    };
    assert_eq!(vf2_match(&g, &pat, 10, 10).count, 0);
}
