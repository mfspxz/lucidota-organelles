use ref_shap::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn kernel_weight_exact() {
    for (k, f, w) in [
        (0, 1, 1.0),
        (0, 3, 1.0 / 3.0),
        (1, 3, 1.0 / 6.0),
        (2, 3, 1.0 / 3.0),
        (0, 4, 0.25),
        (1, 4, 1.0 / 12.0),
        (3, 4, 0.25),
    ] {
        approx(
            handle_op(
                "kernel_weight",
                &json!({"subset_size": k, "feature_count": f}),
            )
            .unwrap()["weight"]
                .as_f64()
                .unwrap(),
            w,
        );
    }
}
#[test]
fn exact_shapley_exact() {
    // v(mask): 0,2,4,10 -> phi0 = .5*2+.5*6 = 4, phi1 = .5*4+.5*8 = 6.
    for (j, phi) in [(0, 4.0), (1, 6.0)] {
        let out = handle_op(
            "exact_shapley",
            &json!({"values": [0, 2, 4, 10],
            "feature_index": j, "feature_count": 2}),
        )
        .unwrap();
        approx(out["shapley_value"].as_f64().unwrap(), phi);
        assert_eq!(out["feature_index"], json!(j));
    }
    // Additive 3-feature game weights 1,2,4: phi = weights (efficiency sum 7).
    let vals = [0, 1, 2, 3, 4, 5, 6, 7];
    for (j, phi) in [(0, 1.0), (1, 2.0), (2, 4.0)] {
        approx(
            handle_op(
                "exact_shapley",
                &json!({"values": vals,
            "feature_index": j, "feature_count": 3}),
            )
            .unwrap()["shapley_value"]
                .as_f64()
                .unwrap(),
            phi,
        );
    }
}
#[test]
fn mean_abs_2d_exact() {
    let out = handle_op(
        "mean_abs",
        &json!({"feature_names": ["a", "b"],
        "tensor": [[1, -2, 99], [3, 4, -99]]}),
    )
    .unwrap();
    assert_eq!(
        out["ranked"],
        json!([
        {"feature": "b", "mean_abs_shap": 3.0},
        {"feature": "a", "mean_abs_shap": 2.0}])
    );
    // Tie keeps input order (stable sort).
    let tie = handle_op(
        "mean_abs",
        &json!({"feature_names": ["a", "b"],
        "tensor": [[2, -2, 0]]}),
    )
    .unwrap();
    assert_eq!(tie["ranked"][0]["feature"], json!("a"));
    assert_eq!(tie["ranked"][1]["feature"], json!("b"));
}
#[test]
fn mean_abs_3d_exact() {
    let out = handle_op(
        "mean_abs",
        &json!({"feature_names": ["a", "b"],
        "tensor": [[[1, -2, 0], [3, 4, 0]], [[-1, 0, 0], [1, -4, 0]]]}),
    )
    .unwrap();
    assert_eq!(
        out["ranked"],
        json!([
        {"feature": "b", "mean_abs_shap": 2.5},
        {"feature": "a", "mean_abs_shap": 1.5}])
    );
}
#[test]
fn kernel_and_exact_malformed_rejected() {
    for (k, f) in [(-1, 3), (3, 3), (4, 3), (0, 0), (0, -1), (0, 1000)] {
        assert!(
            handle_op(
                "kernel_weight",
                &json!({"subset_size": k, "feature_count": f})
            )
            .is_err(),
            "{k}/{f}"
        );
    }
    for bad in [
        json!({"subset_size": 0.5, "feature_count": 3}),
        json!({"subset_size": "0", "feature_count": 3}),
        json!({"feature_count": 3}),
    ] {
        assert!(handle_op("kernel_weight", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"values": [0, 1], "feature_index": -1, "feature_count": 1}),
        json!({"values": [0, 1], "feature_index": 1, "feature_count": 1}),
        json!({"values": [0, 1], "feature_index": 0, "feature_count": 0}),
        json!({"values": [0, 1], "feature_index": 0, "feature_count": -1}),
        json!({"values": [0, 1, 2], "feature_index": 0, "feature_count": 2}),
        json!({"values": [0, "x"], "feature_index": 0, "feature_count": 1}),
        json!({"values": [], "feature_index": 0, "feature_count": 64}),
        json!({"values": [0, 1], "feature_index": 0, "feature_count": 100}),
        // Difference overflows to inf: must not emit JSON null.
        json!({"values": [-1e308, 1e308], "feature_index": 0, "feature_count": 1}),
    ] {
        assert!(handle_op("exact_shapley", &bad).is_err(), "{bad}");
    }
}
#[test]
fn mean_abs_malformed_rejected() {
    for bad in [
        json!({"feature_names": [], "tensor": [[1, 0]]}),
        json!({"feature_names": ["a", "a"], "tensor": [[1, 2, 0]]}),
        json!({"feature_names": [""], "tensor": [[1, 0]]}),
        json!({"feature_names": ["a", 7], "tensor": [[1, 2, 0]]}),
        json!({"feature_names": ["a", "b"], "tensor": []}),
        json!({"feature_names": ["a", "b"], "tensor": [[1, 2]]}),
        json!({"feature_names": ["a"], "tensor": [[1, 2, 0]]}),
        // Ragged: longer second row used to panic, shorter silently truncated.
        json!({"feature_names": ["a"], "tensor": [[1, 0], [1, 2, 0]]}),
        json!({"feature_names": ["a", "b"], "tensor": [[1, 2, 0], [1, 0]]}),
        json!({"feature_names": ["a"], "tensor": [[], [1, 0]]}),
        json!({"feature_names": ["a"], "tensor": [[1, 0], 7]}),
        json!({"feature_names": ["a"], "tensor": [[[1, 0]], [1, 0]]}),
        json!({"feature_names": ["a", "b"], "tensor": [[[1, 2, 0]], [[1, 0]]]}),
        json!({"feature_names": ["a"], "tensor": [[1e308, 0], [1e308, 0]]}),
        json!({"feature_names": ["a"], "tensor": "x"}),
    ] {
        assert!(handle_op("mean_abs", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("tree_tensor", &json!({})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
