use ref_mincost_tree::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn length_exact() {
    let out = handle_op("length", &json!({"a": [0, 0], "b": [3, 4]})).unwrap();
    approx(out["length"].as_f64().unwrap(), 5.0);
    let same = handle_op("length", &json!({"a": [2, 2], "b": [2, 2]})).unwrap();
    approx(same["length"].as_f64().unwrap(), 0.0);
    let neg = handle_op("length", &json!({"a": [-1, -1], "b": [2, 3]})).unwrap();
    approx(neg["length"].as_f64().unwrap(), 5.0);
}

#[test]
fn tree_cost_exact() {
    // r(0,0)-a(3,4)=5, a-b(6,4)=3, b-c(6,0)=4: material 12,
    // distances 0/5/8/12 path_sum 25, cost 12 + 0.2*25 = 17.
    let input = json!({
        "nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 4], "c": [6, 0]},
        "edges": [["r", "a"], ["a", "b"], ["b", "c"]],
        "root": "r"
    });
    let out = handle_op("tree_cost", &input).unwrap();
    approx(out["material"].as_f64().unwrap(), 12.0);
    approx(out["path_sum"].as_f64().unwrap(), 25.0);
    approx(out["cost"].as_f64().unwrap(), 17.0);
    assert_eq!(out["n_nodes"], json!(4));
    assert_eq!(out["n_reached"], json!(4));
    approx(out["distances"]["r"].as_f64().unwrap(), 0.0);
    approx(out["distances"]["a"].as_f64().unwrap(), 5.0);
    approx(out["distances"]["b"].as_f64().unwrap(), 8.0);
    approx(out["distances"]["c"].as_f64().unwrap(), 12.0);
    let mut weighted = input.clone();
    weighted["path_weight"] = json!(0.5);
    let out = handle_op("tree_cost", &weighted).unwrap();
    approx(out["cost"].as_f64().unwrap(), 24.5);
}

#[test]
fn tree_cost_branch_exact() {
    // r-a=5, a-b=3, r-d(0,12)=12: material 20, distances 0/5/8/12,
    // path_sum 25, cost 20 + 0.2*25 = 25.
    let out = handle_op(
        "tree_cost",
        &json!({
            "nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 4], "d": [0, 12]},
            "edges": [["r", "a"], ["a", "b"], ["r", "d"]],
            "root": "r"
        }),
    )
    .unwrap();
    approx(out["material"].as_f64().unwrap(), 20.0);
    approx(out["path_sum"].as_f64().unwrap(), 25.0);
    approx(out["cost"].as_f64().unwrap(), 25.0);
    approx(out["distances"]["d"].as_f64().unwrap(), 12.0);
    // Single node, no edges.
    let one = handle_op(
        "tree_cost",
        &json!({"nodes": {"r": [1, 1]}, "edges": [], "root": "r"}),
    )
    .unwrap();
    approx(one["cost"].as_f64().unwrap(), 0.0);
    assert_eq!(one["n_reached"], json!(1));
}

#[test]
fn length_malformed_rejected() {
    for bad in [
        json!({"a": [0], "b": [3, 4]}),
        json!({"a": [0, 0, 0], "b": [3, 4]}),
        json!({"a": [0, "1"], "b": [3, 4]}),
        json!({"b": [3, 4]}),
        json!({"a": [0, 0]}),
        // Difference overflows to inf; must not emit JSON null.
        json!({"a": [-1e308, 0], "b": [1e308, 0]}),
    ] {
        assert!(handle_op("length", &bad).is_err(), "{bad}");
    }
}

#[test]
fn tree_cost_malformed_shape_rejected() {
    let base = json!({
        "nodes": {"r": [0, 0], "a": [3, 4]},
        "edges": [["r", "a"]],
        "root": "r"
    });
    assert!(handle_op("tree_cost", &base).is_ok());
    for bad in [
        json!({"nodes": {"r": [0, 0]}, "edges": [], "root": "x"}),
        json!({"nodes": {"r": [0, 0]}, "edges": []}),
        json!({"nodes": {}, "edges": [], "root": "r"}),
        json!({"nodes": {"r": [0], "a": [3, 4]}, "edges": [["r", "a"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "x"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "a", "a"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", 7]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "a"]], "root": "r", "path_weight": -0.1}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "a"]], "root": "r", "path_weight": "0.2"}),
        json!({"nodes": {"": [0, 0]}, "edges": [], "root": ""}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "a"], ["r", "a"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "a"], ["a", "r"]], "root": "r"}),
        json!({"nodes": {"r": [0, 0], "a": [3, 4]}, "edges": [["r", "r"], ["r", "a"]], "root": "r"}),
    ] {
        assert!(handle_op("tree_cost", &bad).is_err(), "{bad}");
    }
}

#[test]
fn tree_cost_malformed_topology_overflow_rejected() {
    for bad in [
        // Disconnected: b unreachable, partial cost must not pass as tree cost.
        json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 4]},
               "edges": [["r", "a"]], "root": "r"}),
        // Cycle: triangle is not a tree.
        json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 0]},
               "edges": [["r", "a"], ["a", "b"], ["b", "r"]], "root": "r"}),
        // Material overflow to inf must not emit JSON null.
        json!({"nodes": {"r": [-1e308, 0], "a": [1e308, 0]},
               "edges": [["r", "a"]], "root": "r"}),
        // Cost overflow via path_weight.
        json!({"nodes": {"r": [0, 0], "a": [3, 4]},
               "edges": [["r", "a"]], "root": "r", "path_weight": 1e308}),
    ] {
        assert!(handle_op("tree_cost", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
