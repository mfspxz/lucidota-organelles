//! Wave63 coverage: unknown fields, optionals before graph parse,
//! integral floats, type-id consistency, direct-API guard (HOLD Jan1).
use ref_leiden::{handle_op, leiden, manifest, Graph, NodeMeta};
use serde_json::json;

fn tt() -> serde_json::Value {
    json!({"n":6,"edges":[[0,1],[1,2],[0,2],[3,4],[4,5],[3,5],[2,3]],"seed":42})
}

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("leiden", &tt()).unwrap();
    assert_eq!(r["sizes"], json!([3, 3]));
    assert!((r["modularity"].as_f64().unwrap() - 0.35714285714285715).abs() < 1e-12);
    assert_eq!(r["gamma"], json!(1.0));
    // Absent node_types/type_names keep historical defaults.
    let r = handle_op("leiden", &json!({"n":2,"edges":[[0,1]]})).unwrap();
    assert_eq!(r["sizes"], json!([2]));
}

#[test]
fn unknown_fields_rejected_schema_closed() {
    // Typo'd "gama"/"sed" silently fell back to defaults; schema open.
    let mut v = tt();
    v["gama"] = json!(2.0);
    assert!(handle_op("leiden", &v).is_err());
    let mut v = tt();
    v["sed"] = json!(7);
    assert!(handle_op("leiden", &v).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}

#[test]
fn optionals_validated_before_graph_parse() {
    // gamma/seed were checked only after converting the whole graph, so
    // graph errors masked a bad optional (and vice versa the expensive
    // parse ran first).
    let e = handle_op("leiden", &json!({"n":2,"edges":[[0,99]],"gamma":"x"})).unwrap_err();
    assert!(e.message.contains("gamma"), "{}", e.message);
    let e = handle_op("leiden", &json!({"n":2,"edges":[[0,99]],"seed":"x"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op("leiden", &json!({"n":2,"edges":[[0,99]],"gama":1.0})).unwrap_err();
    assert!(e.message.contains("unknown field"), "{}", e.message);
}

#[test]
fn integral_floats_accepted_and_negative_zero_gamma_normalized() {
    let v = json!({"n":6.0,"edges":[[0.0,1.0,4.0],[1,2],[0,2],[3,4],[4,5],[3,5],[2,3]],
                   "seed":42.0,"node_types":[0.0,0,0,1,1,1],
                   "type_names":["a","b"]});
    let r = handle_op("leiden", &v).unwrap();
    assert_eq!(r["sizes"], json!([3, 3]));
    for bad in [json!(6.5), json!(-1.0)] {
        let mut v = tt();
        v["n"] = bad.clone();
        assert!(handle_op("leiden", &v).is_err(), "{bad}");
    }
    // gamma -0.0 echoed back as -0.0.
    let r = handle_op("leiden", &json!({"n":2,"edges":[[0,1]],"gamma":-0.0})).unwrap();
    assert_eq!(r["gamma"].to_string(), "0.0");
}

#[test]
fn type_id_beyond_supplied_type_names_rejected() {
    // node_types referencing a type_names entry that does not exist
    // silently resolved to "?" downstream.
    assert!(handle_op(
        "leiden",
        &json!({"n":2,"edges":[[0,1]],"node_types":[0,2],"type_names":["a","b"]})
    )
    .is_err());
    assert!(handle_op(
        "leiden",
        &json!({"n":2,"edges":[[0,1]],"node_types":[0,1],"type_names":["a","b"]})
    )
    .is_ok());
    // Without supplied type_names the historical default is preserved.
    assert!(handle_op("leiden", &json!({"n":2,"edges":[[0,1]],"node_types":[0,2]})).is_ok());
}

#[test]
fn direct_leiden_inconsistent_graph_no_panic() {
    // Public Graph fields: out-of-range neighbour panicked in local_move
    // (quality() was guarded in wave32, leiden() was not).
    let meta = |i: usize| NodeMeta {
        id: i.to_string(),
        graph: 0,
        type_id: 0,
        status: String::new(),
    };
    let g = Graph {
        nodes: vec![meta(0), meta(1)],
        type_names: vec!["?".into()],
        edges: vec![],
        und_simple: vec![vec![7], vec![]],
        und_typed: vec![vec![], vec![]],
    };
    let r = leiden(&g, 1.0, 42);
    assert_eq!(r.membership.len(), 2);
    assert_eq!(r.sizes.iter().sum::<usize>(), 2);
    // und_simple longer than nodes also panicked.
    let g = Graph {
        nodes: vec![meta(0)],
        type_names: vec!["?".into()],
        edges: vec![],
        und_simple: vec![vec![1], vec![0]],
        und_typed: vec![vec![], vec![]],
    };
    let r = leiden(&g, 1.0, 42);
    assert_eq!(r.membership.len(), 1);
    assert_eq!(r.sizes.iter().sum::<usize>(), 1);
}
