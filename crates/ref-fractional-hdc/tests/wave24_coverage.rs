use ref_fractional_hdc::handle_op;
use serde_json::json;

fn approx_pairs(v: &serde_json::Value, want: &[[f64; 2]]) {
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), want.len());
    for (got, w) in a.iter().zip(want) {
        for i in 0..2 {
            assert!(
                (got[i].as_f64().unwrap() - w[i]).abs() < 1e-12,
                "{got} vs {w:?}"
            );
        }
    }
}
const DELTA: [[f64; 2]; 2] = [[1.0, 0.0], [0.0, 0.0]];

#[test]
fn bind_unbind_exact() {
    // Circular convolution with delta is identity.
    let y = json!([[0, 1], [1, 0]]);
    let out = handle_op("bind", &json!({"X": DELTA, "Y": y})).unwrap();
    approx_pairs(&out["result"], &[[0.0, 1.0], [1.0, 0.0]]);
    let out = handle_op("unbind", &json!({"Z": y, "Y": DELTA})).unwrap();
    approx_pairs(&out["result"], &[[0.0, 1.0], [1.0, 0.0]]);
    // Scalar elements read as real pairs (preserved convenience).
    let out = handle_op("bind", &json!({"X": [1, 0], "Y": y})).unwrap();
    approx_pairs(&out["result"], &[[0.0, 1.0], [1.0, 0.0]]);
}

#[test]
fn fractional_power_and_similarity_exact() {
    let y = json!([[0, 1], [1, 0]]);
    let out = handle_op("fractional_power", &json!({"Y": y, "alpha": 1})).unwrap();
    approx_pairs(&out["result"], &[[0.0, 1.0], [1.0, 0.0]]);
    let out = handle_op("fractional_power", &json!({"Y": DELTA, "alpha": 0})).unwrap();
    approx_pairs(&out["result"], &DELTA);
    let out = handle_op(
        "similarity",
        &json!({"X": [[3, 0], [4, 0]], "Y": [[4, 0], [3, 0]]}),
    )
    .unwrap();
    assert!((out["similarity"].as_f64().unwrap() - 0.96).abs() < 1e-12);
    let out = handle_op(
        "similarity",
        &json!({"X": [[1, 0], [0, 0]], "Y": [[0, 0], [1, 0]]}),
    )
    .unwrap();
    assert_eq!(out["similarity"], json!(0.0));
}

#[test]
fn bundle_cleanup_encode_exact() {
    let out = handle_op("bundle", &json!({"hvs": [[[1, 0]], [[0, 1]]]})).unwrap();
    // hvs are 1-dim here: bundle of [1] and [i] -> normalized (0.5, 0.5).
    approx_pairs(&out["result"], &[[0.7071067811865475, 0.7071067811865475]]);
    let out = handle_op(
        "cleanup",
        &json!({"query": [[1, 0], [0, 0]],
        "codebook": [[[0, 0], [1, 0]], [[1, 0], [0, 0]]]}),
    )
    .unwrap();
    assert_eq!(out["index"], json!(1));
    assert!((out["score"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let out = handle_op(
        "encode_sequence",
        &json!({"items": [[[3, 0], [4, 0]]], "pos": DELTA}),
    )
    .unwrap();
    approx_pairs(&out["result"], &[[0.6, 0.0], [0.8, 0.0]]);
}

#[test]
fn reject_dimension_mismatch() {
    assert!(handle_op("bind", &json!({"X": DELTA, "Y": [[1, 0]]})).is_err());
    assert!(handle_op("unbind", &json!({"Z": DELTA, "Y": [[1, 0]]})).is_err());
    assert!(handle_op("similarity", &json!({"X": DELTA, "Y": [[1, 0]]})).is_err());
    assert!(handle_op(
        "fractional_blend",
        &json!({"X": DELTA, "Y": [[1, 0]], "alpha": 0.5})
    )
    .is_err());
    assert!(handle_op("cleanup", &json!({"query": DELTA, "codebook": [[[1, 0]]]})).is_err());
    assert!(
        handle_op(
            "bundle",
            &json!({"hvs": [[[1, 0]], [[0, 1]]], "weights": [1]})
        )
        .is_err(),
        "weights length mismatch"
    );
    assert!(handle_op(
        "encode_sequence",
        &json!({"items": [DELTA], "pos": [[1, 0]]})
    )
    .is_err());
}

#[test]
fn reject_empty_and_zero_weight() {
    assert!(handle_op("bind", &json!({"X": [], "Y": []})).is_err());
    assert!(handle_op("similarity", &json!({"X": [], "Y": []})).is_err());
    assert!(
        handle_op("bundle", &json!({"hvs": [[]]})).is_err(),
        "zero-dim hv"
    );
    assert!(
        handle_op(
            "bundle",
            &json!({"hvs": [[[1, 0]], [[0, 1]]], "weights": [1, -1]})
        )
        .is_err(),
        "zero-sum weights"
    );
    assert!(
        handle_op("bundle", &json!({"hvs": [[[1, 0]]], "weights": [-2]})).is_err(),
        "negative-sum weights"
    );
    assert!(handle_op("cleanup", &json!({"query": DELTA, "codebook": []})).is_err());
    assert!(handle_op("bundle", &json!({"hvs": []})).is_err());
}

#[test]
fn reject_overflow_alpha_and_huge_dim() {
    assert!(handle_op("fractional_power", &json!({"Y": DELTA, "alpha": 1e308})).is_err());
    assert!(handle_op("fractional_power", &json!({"Y": DELTA, "alpha": "0.5"})).is_err());
    // Huge components overflow norms to NaN (cleanup max_by panic class).
    assert!(handle_op(
        "similarity",
        &json!({"X": [[1e308, 1e308]], "Y": [[1e308, 0]]})
    )
    .is_err());
    assert!(handle_op(
        "cleanup",
        &json!({"query": [[1e308, 1e308]],
        "codebook": [[[1e308, 0]], [[0, 1]]]})
    )
    .is_err());
    let big: Vec<_> = (0..8193).map(|_| json!([0, 0])).collect();
    assert!(
        handle_op("bind", &json!({"X": big, "Y": big})).is_err(),
        "unbounded DFT dim"
    );
}
