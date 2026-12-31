use ref_components::{
    handle_op, organelle, partitions_equal, profile_components, size_distribution, Graph, NodeMeta,
};
use serde_json::json;
use std::collections::HashSet;

#[test]
fn valid_absent_defaults_preserved() {
    let out = handle_op("components", &json!({"n": 3, "edges": [[0, 1]]})).unwrap();
    assert_eq!(out["sizes"], json!([2, 1]));
    assert_eq!(out["bridges_supplied"], json!(0));
    assert_eq!(out["profiles"].as_array().unwrap().len(), 2);
}

#[test]
fn defect_open_schema_and_unbounded_echo() {
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let huge = "x".repeat(100_000);
    let e = handle_op("components", &json!({"n": 1, "edges": [], huge.clone(): 1})).unwrap_err();
    assert!(e.message.len() < 256, "echo {}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 256, "op echo {}", e.message.len());
}

#[test]
fn defect_control_char_identities() {
    for bad in ["a\u{1}b", "a\u{7f}b", "a\tb"] {
        assert!(
            handle_op(
                "components",
                &json!({"n": 1, "edges": [], "node_ids": [bad]})
            )
            .is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op(
                "components",
                &json!({"n": 1, "edges": [], "type_names": [bad]})
            )
            .is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn defect_direct_api_panics() {
    let g = Graph {
        nodes: (0..3)
            .map(|i| NodeMeta {
                id: i.to_string(),
                graph: 0,
                type_id: 0,
                status: String::new(),
            })
            .collect(),
        type_names: vec!["?".into()],
        edges: vec![(0, 99, 0)],
        und_simple: vec![vec![], vec![], vec![]],
        und_typed: vec![vec![], vec![], vec![]],
    };
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
    // Inconsistent comp/sizes: cyclomatic underflowed (panic/wrap).
    let profiles = profile_components(&g, &[0, 0, 0], &[3], &HashSet::new(), 1);
    assert_eq!(profiles[0].cyclomatic_number, 0);
    let empty = Graph {
        nodes: vec![],
        type_names: vec![],
        edges: vec![],
        und_simple: vec![],
        und_typed: vec![],
    };
    assert!(profile_components(&empty, &[], &[1], &HashSet::new(), 1)[0]
        .share_of_nodes
        .is_finite());
}

#[test]
fn defect_optional_mistypes_masked_by_bad_graph() {
    let e = handle_op("components", &json!({"edges": [], "top_k": "x"})).unwrap_err();
    assert!(e.message.contains("top_k"), "{}", e.message);
    let e = handle_op("components", &json!({"edges": [], "bridges": "x"})).unwrap_err();
    assert!(e.message.contains("bridges"), "{}", e.message);
    let e = handle_op(
        "components",
        &json!({"n": 2, "edges": [[0, 9]], "top_k": -1}),
    )
    .unwrap_err();
    assert!(e.message.contains("top_k"), "{}", e.message);
}

#[test]
fn guard_partition_and_distribution_properties() {
    assert!(partitions_equal(&[0, 0, 1], &[7, 7, 3]));
    assert!(!partitions_equal(&[0, 0, 1], &[7, 3, 3]));
    let d = size_distribution(&[1, 1, 8]);
    assert_eq!(d.n_nodes, 10);
    assert!((0.0..=1.0).contains(&d.gini));
    assert!((d.top1_share - 0.8).abs() < 1e-12);
}
