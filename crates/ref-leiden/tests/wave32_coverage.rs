// Wave32: ref-leiden was 6-test (718 LOC).
use ref_leiden::handle_op;
use serde_json::json;
fn tt() -> serde_json::Value {
    json!({"n":6,"edges":[[0,1],[1,2],[0,2],[3,4],[4,5],[3,5],[2,3]],"seed":42})
}
#[test]
fn exact_modularity_and_rb() {
    let r = handle_op("leiden", &tt()).unwrap();
    assert_eq!(r["sizes"], json!([3, 3]));
    assert!((r["modularity"].as_f64().unwrap() - 0.35714285714285715).abs() < 1e-12);
    // m=7, each community L=3, degree sum 7: rb = 2*(3 - 49/28) = 2.5
    assert!((r["rb_quality"].as_f64().unwrap() - 2.5).abs() < 1e-12);
    assert_eq!(r["gamma"], json!(1.0));
}
#[test]
fn gamma_seed_mistyped_or_out_of_range_rejected_defaults_kept() {
    for bad in [
        json!({"n":2,"edges":[[0,1]],"gamma":"1"}),
        json!({"n":2,"edges":[[0,1]],"gamma":-1.0}),
        json!({"n":2,"edges":[[0,1]],"gamma":1e308}),
        json!({"n":2,"edges":[[0,1]],"gamma":true}),
        json!({"n":2,"edges":[[0,1]],"seed":"42"}),
        json!({"n":2,"edges":[[0,1]],"seed":-1}),
        json!({"n":2,"edges":[[0,1]],"seed":1.5}),
    ] {
        assert!(handle_op("leiden", &bad).is_err(), "{bad}");
    }
    // absent gamma/seed keep defaults (gamma=1)
    let r = handle_op("leiden", &json!({"n":2,"edges":[[0,1]]})).unwrap();
    assert_eq!(r["gamma"], json!(1.0));
    assert_eq!(r["sizes"], json!([2]));
}
#[test]
fn pred_and_node_types_not_silently_truncated_or_defaulted() {
    for bad in [
        json!({"n":2,"edges":[[0,1,256]]}),
        json!({"n":2,"edges":[[0,1,"x"]]}),
        json!({"n":2,"edges":[[0,1,-1]]}),
        json!({"n":2,"edges":[[0,1]],"node_types":[0,256]}),
        json!({"n":2,"edges":[[0,1]],"node_types":[0,"x"]}),
        json!({"n":2,"edges":[[0,1]],"node_types":"x"}),
        json!({"n":2,"edges":[[0,1]],"node_types":[0]}),
        json!({"n":2,"edges":[[0,1]],"node_ids":["a"]}),
        json!({"n":2,"edges":[[0,1]],"node_ids":["a",7]}),
        json!({"n":2,"edges":[[0,1]],"type_names":[7]}),
    ] {
        assert!(handle_op("leiden", &bad).is_err(), "{bad}");
    }
    let ok = json!({"n":2,"edges":[[0,1,5]],"node_types":[0,1],"node_ids":["a","b"],"type_names":["t0","t1"]});
    assert!(handle_op("leiden", &ok).is_ok());
}
#[test]
fn edges_and_strings_bounded() {
    let big = json!({"n":2,"edges":vec![json!([0,1]); 1_000_001]});
    assert!(handle_op("leiden", &big).is_err());
    let long_id = "x".repeat(257);
    assert!(handle_op("leiden", &json!({"n":1,"edges":[],"node_ids":[long_id]})).is_err());
}
#[test]
fn non_object_and_unknown_op() {
    assert!(handle_op("leiden", &json!([1, 2])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"n":"garbage"})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn quality_inconsistent_graph_no_panic() {
    // membership shorter than node count / neighbour out of range used to panic
    let g = ref_leiden::Graph {
        nodes: vec![],
        type_names: vec![],
        edges: vec![],
        und_simple: vec![vec![7]],
        und_typed: vec![vec![]],
    };
    assert_eq!(ref_leiden::quality(&g, &[], 1.0), (0.0, 0.0));
    // public leiden with non-finite gamma falls back, sizes still sum to n
    let r = handle_op("leiden", &json!({"n":3,"edges":[],"seed":1})).unwrap();
    assert_eq!(r["sizes"], json!([1, 1, 1]));
    assert!(r["modularity"].as_f64().unwrap().is_finite());
}
