use ref_auc::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn auc(pos: serde_json::Value, neg: serde_json::Value) -> serde_json::Value {
    handle_op("auc", &json!({"pos": pos, "neg": neg})).unwrap()
}

#[test]
fn known_values_exact() {
    let out = auc(json!([0.9, 0.8, 0.4]), json!([0.7, 0.3]));
    approx(out["auc"].as_f64().unwrap(), 5.0 / 6.0);
    assert_eq!(out["n_pos"], json!(3));
    assert_eq!(out["n_neg"], json!(2));
    approx(
        auc(json!([2, 3]), json!([0, 1]))["auc"].as_f64().unwrap(),
        1.0,
    );
    approx(
        auc(json!([0, 1]), json!([2, 3]))["auc"].as_f64().unwrap(),
        0.0,
    );
}

#[test]
fn ties_count_half_exact() {
    approx(
        auc(json!([0.5, 0.5]), json!([0.5, 0.0]))["auc"]
            .as_f64()
            .unwrap(),
        0.75,
    );
    approx(
        auc(json!([1, 1]), json!([1, 1]))["auc"].as_f64().unwrap(),
        0.5,
    );
    // -0.0 and 0.0 are the same score: a tie, not a win/loss.
    approx(
        auc(json!([0.0]), json!([-0.0]))["auc"].as_f64().unwrap(),
        0.5,
    );
}

#[test]
fn order_and_scale_invariant() {
    let a = auc(json!([0.9, 0.8, 0.4]), json!([0.7, 0.3]))["auc"]
        .as_f64()
        .unwrap();
    let b = auc(json!([0.4, 0.9, 0.8]), json!([0.3, 0.7]))["auc"]
        .as_f64()
        .unwrap();
    approx(a, b);
    // Strictly monotone rescaling (x -> 1000x - 7) cannot change ranks.
    let c = auc(json!([893, 793, 393]), json!([693, 293]))["auc"]
        .as_f64()
        .unwrap();
    approx(a, c);
}

#[test]
fn malformed_rejected() {
    for bad in [
        json!({"pos": [], "neg": [1]}),
        json!({"pos": [1], "neg": []}),
        json!({"pos": [1]}),
        json!({"neg": [1]}),
        json!({"pos": "1", "neg": [1]}),
        json!({"pos": [1, "a"], "neg": [1]}),
        json!({"pos": [true], "neg": [1]}),
        json!({"pos": [null], "neg": [1]}),
        json!({}),
    ] {
        assert!(handle_op("auc", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("bogus", &json!({"pos": [1], "neg": [0]})).is_err());
}

#[test]
fn extreme_scores_not_null() {
    let out = auc(json!([1e308, -1e308]), json!([0.0]));
    approx(out["auc"].as_f64().unwrap(), 0.5);
    approx(
        auc(json!([1e308]), json!([-1e308]))["auc"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        auc(json!([5e-324]), json!([0.0]))["auc"].as_f64().unwrap(),
        1.0,
    );
}

#[test]
fn complement_symmetry() {
    // Swapping pos/neg complements AUC (ties included).
    let a = auc(json!([0.9, 0.5, 0.5]), json!([0.5, 0.1]))["auc"]
        .as_f64()
        .unwrap();
    let b = auc(json!([0.5, 0.1]), json!([0.9, 0.5, 0.5]))["auc"]
        .as_f64()
        .unwrap();
    approx(a + b, 1.0);
    approx(a, 5.0 / 6.0);
}
