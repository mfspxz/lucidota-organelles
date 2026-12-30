use ref_tropical_belief::handle_op;
use serde_json::json;
fn nodes() -> serde_json::Value {
    json!({"a": [0.0,0.0], "b": [3.0,4.0], "c": [3.0,9.0]})
}

#[test]
fn valid_semantics_preserved() {
    // null = -inf encoding preserved; node_order optional.
    let r = handle_op(
        "t_ops",
        &json!({"A": [[1.0, null]], "B": [[3.0, 1.0]], "coeffs": [0.0], "x": [2.0]}),
    )
    .unwrap();
    assert_eq!(r["t_mul"], json!([4.0, null]));
    let r = handle_op(
        "propagation",
        &json!({"nodes": nodes(), "edges": [["a","b"],["b","c"]], "root": "a",
                "node_order": ["a","b","c"], "init_log_belief": {"a": 0.0}}),
    )
    .unwrap();
    assert_eq!(r["belief_log"]["b"], json!(-5.0));
    let r = handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [0.0], "likelihood_log": [0.0], "false_pos_log": null}),
    )
    .unwrap();
    assert_eq!(r["posterior_log"], json!([0.0]));
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op(
        "bayes",
        &json!({"prior": [0.5], "likelihood": [0.9], "false_positive": 0.1,
                "log_vals": [0.0], "prior2": [0.5]})
    )
    .is_err());
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","b"]], "root": "a", "roots": "a"})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1.0]], "B": [[1.0]], "coeffs": [0.0], "x": [1.0], "C": [[1.0]]})
    )
    .is_err());
    assert!(handle_op("bayes", &json!([1, 2])).is_err());
}

#[test]
fn graph_shape_panics_and_silent_drops_rejected() {
    // Node position length 1 panicked; length 3 silently truncated.
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": {"a": [0.0], "b": [1.0,0.0]}, "edges": [["a","b"]], "root": "a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": {"a": [0.0,0.0,9.0], "b": [1.0,0.0]}, "edges": [["a","b"]], "root": "a"})
    )
    .is_err());
    // Mistyped nodes silently became empty.
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": "a,b", "edges": [], "root": "a"})
    )
    .is_err());
    // Edge to unknown node / unknown root panicked.
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","z"]], "root": "a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","b"],["b","c"]], "root": "z"})
    )
    .is_err());
    // Self-loop and duplicate edges.
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","a"],["a","b"],["b","c"]], "root": "a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","b"],["b","a"],["b","c"]], "root": "a"})
    )
    .is_err());
    // Disconnected tree: dist silently omitted unreachable nodes.
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": nodes(), "edges": [["a","b"]], "root": "a"})
    )
    .is_err());
    // Padded / blank / pipe-containing node names (edge_len key collision).
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": {" a": [0.0,0.0], "b": [1.0,0.0]}, "edges": [[" a","b"]], "root": " a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes": {"a|b": [0.0,0.0], "c": [1.0,0.0]}, "edges": [["a|b","c"]], "root": "a|b"})
    )
    .is_err());
}

#[test]
fn node_order_and_init_validated() {
    let base = |patch: serde_json::Value| {
        let mut input = json!({"nodes": nodes(), "edges": [["a","b"],["b","c"]], "root": "a",
                               "init_log_belief": {"a": 0.0}});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        handle_op("propagation", &input)
    };
    assert!(base(json!({})).is_ok());
    assert!(base(json!({"node_order": ["a", "a", "b", "c"]})).is_err());
    assert!(base(json!({"node_order": ["a", "b"]})).is_err()); // missing c
    assert!(base(json!({"node_order": ["a", "b", "z"]})).is_err());
    assert!(base(json!({"node_order": "abc"})).is_err());
    // init: unknown node panicked; mistyped value panicked; non-object dropped.
    assert!(base(json!({"init_log_belief": {"z": 0.0}})).is_err());
    assert!(base(json!({"init_log_belief": {"a": "high"}})).is_err());
    assert!(base(json!({"init_log_belief": [0.0]})).is_err());
    assert!(base(json!({"root": "z"})).is_err());
}

#[test]
fn vector_shape_range_and_overflow_rejected() {
    // t_ops shape mismatch zip-truncated; ragged matmul panicked/truncated.
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1.0,2.0]], "B": [[1.0]], "coeffs": [0.0], "x": [1.0]})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1.0],[2.0,3.0]], "B": [[1.0,0.0],[0.0,1.0]], "coeffs": [0.0], "x": [1.0]})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A": [], "B": [], "coeffs": [0.0], "x": [1.0]})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1.0]], "B": [[1.0]], "coeffs": [], "x": [1.0]})
    )
    .is_err());
    // +inf overflow serialized as null, indistinguishable from -inf encoding.
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1e308]], "B": [[1e308]], "coeffs": [0.0], "x": [1.0]})
    )
    .is_err());
    // bayes: length mismatch, out-of-range probabilities, empty, all-null logs.
    assert!(handle_op(
        "bayes",
        &json!({"prior": [0.5,0.5], "likelihood": [0.9], "false_positive": 0.1, "log_vals": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior": [1.5], "likelihood": [0.9], "false_positive": 0.1, "log_vals": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior": [0.5], "likelihood": [0.9], "false_positive": 2.0, "log_vals": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior": [], "likelihood": [], "false_positive": 0.1, "log_vals": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior": [0.5], "likelihood": [0.9], "false_positive": 0.1, "log_vals": [null, null]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior": [0.5], "likelihood": [0.9], "false_positive": 0.1, "log_vals": []})
    )
    .is_err());
    // tropical_bayes_log: missing false_pos_log silently -inf; mismatch; overflow.
    assert!(handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [0.0], "likelihood_log": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [0.0,0.0], "likelihood_log": [0.0], "false_pos_log": null})
    )
    .is_err());
    assert!(handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [1e308], "likelihood_log": [1e308], "false_pos_log": null})
    )
    .is_err());
    // hybrid: empty prior panicked on argmax unwrap.
    assert!(handle_op(
        "hybrid_score",
        &json!({"nodes": {"a": [0.0,0.0]}, "edges": [], "root": "a",
                "prior": [], "likelihood": [], "false_positive": 0.1})
    )
    .is_err());
    // hybrid prior 0 => ln(0) belief, NaN score serialized as null.
    assert!(handle_op(
        "hybrid_score",
        &json!({"nodes": {"a": [0.0,0.0]}, "edges": [], "root": "a",
                "prior": [0.0], "likelihood": [0.9], "false_positive": 0.1})
    )
    .is_err());
}

#[test]
fn unbounded_inputs_capped() {
    // Matrix with 513 rows.
    let a: Vec<_> = (0..513).map(|_| json!([1.0])).collect();
    assert!(handle_op(
        "t_ops",
        &json!({"A": a, "B": a, "coeffs": [0.0], "x": [1.0]})
    )
    .is_err());
    // Polyval quadratic: 2000 coeffs x 2000 xs.
    let coeffs: Vec<_> = (0..2000).map(|_| json!(0.0)).collect();
    let xs: Vec<_> = (0..2000).map(|_| json!(1.0)).collect();
    assert!(handle_op(
        "t_ops",
        &json!({"A": [[1.0]], "B": [[1.0]], "coeffs": coeffs, "x": xs})
    )
    .is_err());
    // 513 nodes (propagation is cubic in node count).
    let mut nmap = serde_json::Map::new();
    for i in 0..513 {
        nmap.insert(format!("n{i}"), json!([0.0, 0.0]));
    }
    assert!(handle_op(
        "propagation",
        &json!({"nodes": nmap, "edges": [], "root": "n0", "init_log_belief": {"n0": 0.0}})
    )
    .is_err());
}
