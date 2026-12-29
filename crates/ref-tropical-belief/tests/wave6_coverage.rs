// Wave6 thin-coverage: ref-tropical-belief had 1 manifest test / 344 src LOC.
use ref_tropical_belief::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, expected: f64) {
    let got = v.as_f64().unwrap();
    assert!((got - expected).abs() < 1e-9, "{got} != {expected}");
}

#[test]
fn t_ops_exact_with_null_as_neg_inf() {
    let r = handle_op(
        "t_ops",
        &json!({"A": [[1.0, null], [0.0, 2.0]], "B": [[3.0, 1.0], [1.0, 1.0]],
                "coeffs": [0.0, 1.0], "x": [2.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(r["t_add"], json!([3.0, 1.0, 1.0, 2.0]));
    assert_eq!(r["t_mul"], json!([4.0, null, 1.0, 3.0]));
    assert_eq!(r["t_matmul"], json!([[4.0, 2.0], [3.0, 3.0]]));
    // max(0, 1 + x): x=2 -> 3, x=0 -> 1.
    assert_eq!(r["t_polyval"], json!([3.0, 1.0]));
}

#[test]
fn tree_metrics_distances_345() {
    let r = handle_op(
        "tree_metrics",
        &json!({"nodes": {"a": [0.0, 0.0], "b": [3.0, 4.0], "c": [3.0, 9.0]},
                "edges": [["a", "b"], ["b", "c"]], "root": "a"}),
    )
    .unwrap();
    approx(&r["edge_len"]["a|b"], 5.0);
    approx(&r["edge_len"]["b|c"], 5.0);
    approx(&r["dist"]["a"], 0.0);
    approx(&r["dist"]["c"], 10.0);
}

#[test]
fn bayes_marginal_posterior_entropy_log_to_prob() {
    let r = handle_op(
        "bayes",
        &json!({"prior": [0.5, 0.2], "likelihood": [0.9, 0.5],
                "false_positive": 0.1,
                "log_vals": [0.0, null, std::f64::consts::LN_2]}),
    )
    .unwrap();
    approx(&r["marginal"][0], 0.5);
    approx(&r["marginal"][1], 0.18);
    approx(&r["posterior"][0], 0.9);
    approx(&r["posterior"][1], 5.0 / 9.0);
    // -(0.9 ln 0.9 + (5/9) ln(5/9))
    approx(&r["entropy"], 0.4213726112598875);
    approx(&r["log_to_prob"][0], 1.0 / 3.0);
    approx(&r["log_to_prob"][1], 0.0);
    approx(&r["log_to_prob"][2], 2.0 / 3.0);
}

#[test]
fn tropical_bayes_log_exact() {
    let r = handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [-1.0], "likelihood_log": [-2.0],
                "false_pos_log": -0.5}),
    )
    .unwrap();
    // ll_true=-3, ll_false=-1.5, marginal=max=-1.5, posterior=-3-(-1.5).
    assert_eq!(r["marginal_log"], json!([-1.5]));
    assert_eq!(r["posterior_log"], json!([-1.5]));

    let r = handle_op(
        "tropical_bayes_log",
        &json!({"prior_log": [0.0], "likelihood_log": [0.0],
                "false_pos_log": null}),
    )
    .unwrap();
    assert_eq!(r["posterior_log"], json!([0.0]));
}

#[test]
fn propagation_decays_by_edge_length() {
    let r = handle_op(
        "propagation",
        &json!({"nodes": {"a": [0.0, 0.0], "b": [3.0, 4.0], "c": [3.0, 9.0]},
                "edges": [["a", "b"], ["b", "c"]], "root": "a",
                "init_log_belief": {"a": 0.0}}),
    )
    .unwrap();
    approx(&r["belief_log"]["a"], 0.0);
    approx(&r["belief_log"]["b"], -5.0);
    approx(&r["belief_log"]["c"], -10.0);
}

#[test]
fn hybrid_score_single_node_and_unknown_op() {
    let r = handle_op(
        "hybrid_score",
        &json!({"nodes": {"a": [0.0, 0.0]}, "edges": [], "root": "a",
                "prior": [0.5], "likelihood": [0.9], "false_positive": 0.1}),
    )
    .unwrap();
    // posterior 0.9, entropy -0.9 ln 0.9, expected_cost ln 2,
    // score = 0.5 * entropy + 0.5 * ln 2.
    approx(&r["entropy"], 0.09482446409204366);
    approx(&r["expected_cost"], std::f64::consts::LN_2);
    approx(
        &r["score"],
        0.5 * 0.09482446409204366 + 0.5 * std::f64::consts::LN_2,
    );
    assert!(handle_op("nope", &json!({})).is_err());
}
