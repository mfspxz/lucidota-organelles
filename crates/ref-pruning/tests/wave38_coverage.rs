use ref_pruning::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"t": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd lam/alpha must not silently fall back to 1.0/0.2.
    assert!(handle_op("probability", &json!({"t": 1, "lamm": 0.0})).is_err());
    assert!(handle_op("probability", &json!({"t": 1, "alphaa": 0.0})).is_err());
    assert!(handle_op("probability", &json!({"t": 1, "edges": []})).is_err());
    assert!(handle_op(
        "prune_edges",
        &json!({"t": 1, "edges": [], "seed": 1, "extra": 1})
    )
    .is_err());
    assert!(handle_op("probability", &json!([1])).is_err());
    assert!(handle_op("prune_edges", &json!("x")).is_err());
}

#[test]
fn caps_enforced() {
    let edges: Vec<_> = (0..100_001).collect();
    assert!(handle_op("prune_edges", &json!({"t": 1, "edges": edges, "seed": 1})).is_err());
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op("probability", &json!({"t": 0, "lam": -0.0, "alpha": 0.2})).unwrap();
    let p = out["probability"].as_f64().unwrap();
    assert_eq!(p, 0.0);
    assert!(p.is_sign_positive(), "probability must not be -0.0");
    let out = handle_op(
        "prune_edges",
        &json!({"t": 0, "lam": -0.0, "edges": [1, 2], "seed": 7}),
    )
    .unwrap();
    assert!(out["probability"].as_f64().unwrap().is_sign_positive());
    assert_eq!(out["n_kept"], json!(2));
}

#[test]
fn exact_values() {
    // min(1, 2*exp(-0.2*5)) = 2*exp(-1).
    let out = handle_op("probability", &json!({"t": 5, "lam": 2, "alpha": 0.2})).unwrap();
    assert!((out["probability"].as_f64().unwrap() - 0.7357588823428847).abs() < 1e-15);
    // CPython Random(7): draws >= 0.5 at positions 2 and 4 (0-based).
    let out = handle_op(
        "prune_edges",
        &json!({"t": 0, "lam": 0.5, "alpha": 0.2,
        "edges": ["a", "b", "c", "d", "e", "f"], "seed": 7}),
    )
    .unwrap();
    assert_eq!(out["kept"], json!(["c", "e"]));
    assert_eq!(out["n_in"], json!(6));
    assert_eq!(out["n_kept"], json!(2));
    // p capped at 1 prunes everything; alpha*t overflow still yields p=0.
    let out = handle_op("probability", &json!({"t": 0, "lam": 100})).unwrap();
    assert_eq!(out["probability"].as_f64().unwrap(), 1.0);
    let out = handle_op(
        "probability",
        &json!({"t": 1e308, "lam": 1, "alpha": 1e308}),
    )
    .unwrap();
    assert_eq!(out["probability"].as_f64().unwrap(), 0.0);
}

#[test]
fn defaults_preserved() {
    // Absent lam=1.0, alpha=0.2: exp(-1) at t=5.
    let out = handle_op("probability", &json!({"t": 5})).unwrap();
    assert!((out["probability"].as_f64().unwrap() - 0.36787944117144233).abs() < 1e-15);
    let out = handle_op("prune_edges", &json!({"t": 5, "edges": [], "seed": 1})).unwrap();
    assert_eq!(out["kept"], json!([]));
    assert_eq!(out["n_in"], json!(0));
}
