use ref_kan::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("basis", &json!({"x": [0], "grid": [-1, 1], "bogus": 1})).is_err());
    assert!(
        handle_op("basis", &json!({"x": [0], "grid": [-1, 1], "kk": 2})).is_err(),
        "typo k silently defaulted"
    );
    assert!(handle_op("basis", &json!([0])).is_err(), "non-object");
    // Nested layer unknown fields.
    assert!(handle_op(
        "forward",
        &json!({"x": [[0]],
                "layers": [{"spline_weights": [[[0, 0, 0]]],
                            "grid": [-1, 1], "bogus": 1}]})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_forward_k_not_silent() {
    assert_eq!(
        handle_op("basiss", &json!({})).unwrap_err().code,
        "not_found"
    );
    // Top-level k is unused by forward: it must not be silently ignored
    // (nor validated as if used).
    assert!(handle_op(
        "forward",
        &json!({"x": [[0]], "k": 5,
                "layers": [{"spline_weights": [[[0, 0, 0]]],
                            "grid": [-1, 1]}]})
    )
    .is_err());
}
#[test]
fn vacuous_empty_inputs_rejected() {
    assert!(handle_op("basis", &json!({"x": [], "grid": [-1, 1]})).is_err());
    // Empty batch / zero input dim / zero output dim layer.
    assert!(handle_op(
        "layer",
        &json!({"x": [], "spline_weights": [[[]]], "grid": [-1, 1]})
    )
    .is_err());
    assert!(handle_op(
        "layer",
        &json!({"x": [[]], "spline_weights": [[]], "grid": [-1, 1]})
    )
    .is_err());
    assert!(handle_op(
        "layer",
        &json!({"x": [[0]], "spline_weights": [], "grid": [-1, 1]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    // init_layer product n_out*n_in*n_basis: per-dim caps alone allowed
    // 4096x4096x~4097 allocation. 1000x1000x6 = 6M elements rejected.
    assert!(handle_op(
        "init_layer",
        &json!({"n_in": 1000, "n_out": 1000, "grid_size": 5})
    )
    .is_err());
    // Basis work x*grid*k > 10M.
    let x = vec![0.0; 20_000];
    let grid: Vec<f64> = (0..1_000).map(|i| i as f64).collect();
    assert!(handle_op("basis", &json!({"x": x, "grid": grid})).is_err());
    // Layer weights elements > 100k: 400x400 basis-3 weights.
    let w = vec![vec![vec![0.0; 3]; 400]; 400];
    assert!(handle_op(
        "layer",
        &json!({"x": [vec![0.0; 400]], "spline_weights": w,
                "grid": [-1, 1]})
    )
    .is_err());
    // Forward layers count capped.
    let layers: Vec<_> = (0..100_001)
        .map(|_| json!({"spline_weights": [[[0, 0, 0]]], "grid": [-1, 1]}))
        .collect();
    assert!(handle_op("forward", &json!({"x": [[0]], "layers": layers})).is_err());
}
#[test]
fn overflow_rejected_not_null() {
    // Weight sum overflow (two input dims, partition of unity each)
    // -> inf -> JSON null.
    assert!(handle_op(
        "layer",
        &json!({"x": [[0, 0]],
                "spline_weights": [[[1e308, 1e308, 1e308],
                                    [1e308, 1e308, 1e308]]],
                "grid": [-1, 1]})
    )
    .is_err());
    // Wave79: grid-span/init interpolation overflow had finite results
    // (scaled fallback); the genuine weight-sum overflow above stays
    // rejected. Assertions adjusted with that documented reason.
    let v = handle_op("basis", &json!({"x": [0], "grid": [-1e308, 1e308]})).unwrap();
    let row_sum: f64 = v["basis"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .sum();
    assert!((row_sum - 1.0).abs() < 1e-9);
    let v = handle_op(
        "init_layer",
        &json!({"n_in": 1, "n_out": 1, "grid_size": 3,
                "grid_range": [-1e308, 1e308]}),
    )
    .unwrap();
    assert_eq!(v["grid"], json!([-1e308, 0.0, 1e308]));
}
#[test]
fn neg_zero_and_valid_semantics_preserved() {
    // Zero weights -> +0.0 output, never -0.0.
    let out = handle_op(
        "layer",
        &json!({"x": [[-0.5]],
                "spline_weights": [[[-0.0, -0.0, -0.0]]],
                "grid": [-1, 1]}),
    )
    .unwrap();
    assert_eq!(out["output"].to_string(), "[[0.0]]");
    // Absent k defaults to 3 (n_basis = grid+1); init defaults preserved.
    let out = handle_op("init_layer", &json!({"n_in": 2, "n_out": 1})).unwrap();
    assert_eq!(out["k"], 3);
    assert_eq!(out["grid"].as_array().unwrap().len(), 5);
    // x outside grid: all-zero basis row (preserved semantics).
    let out = handle_op("basis", &json!({"x": [5], "grid": [-1, 1]})).unwrap();
    assert!(out["basis"][0]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v.as_f64() == Some(0.0)));
}
