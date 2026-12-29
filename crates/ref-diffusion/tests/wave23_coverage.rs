use ref_diffusion::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-12, "{v} vs {want}");
}

#[test]
fn schedule_exact() {
    let out = handle_op("schedule", &json!({"T": 2, "schedule": "linear"})).unwrap();
    let ab = out["alpha_bars"].as_array().unwrap();
    assert_eq!(ab.len(), 3);
    approx(&ab[0], 1.0);
    approx(&ab[1], 0.9999);
    approx(&ab[2], 0.979902);
    let out = handle_op("schedule", &json!({"T": 1, "schedule": "linear"})).unwrap();
    assert_eq!(out["alpha_bars"], json!([1.0, 0.9999]));
    // Absent schedule defaults to cosine (preserved).
    let out = handle_op("schedule", &json!({"T": 1})).unwrap();
    assert_eq!(out["alpha_bars"], json!([1.0, 1e-9]));
    let out = handle_op("schedule", &json!({"T": 4, "schedule": "cosine"})).unwrap();
    let ab = out["alpha_bars"].as_array().unwrap();
    assert_eq!(ab.len(), 5);
    approx(&ab[0], 1.0);
    approx(&ab[1], 0.8470121613269047);
    approx(&ab[2], 0.49384359044063775);
    approx(&ab[3], 0.1442721023857358);
    approx(&ab[4], 1e-9);
}

#[test]
fn schedule_strict() {
    // T=0 was NaN -> JSON null (cosine) / vacuous [1.0] (linear).
    assert!(handle_op("schedule", &json!({"T": 0})).is_err());
    assert!(handle_op("schedule", &json!({"T": 0, "schedule": "linear"})).is_err());
    // T<0 panicked on f[0] (cosine).
    assert!(handle_op("schedule", &json!({"T": -1})).is_err());
    assert!(handle_op("schedule", &json!({"T": -1, "schedule": "linear"})).is_err());
    // Unbounded T allocation cap.
    assert!(handle_op("schedule", &json!({"T": 100001})).is_err());
    // Mistyped schedule must not silently become cosine.
    assert!(handle_op("schedule", &json!({"T": 4, "schedule": 42})).is_err());
    assert!(handle_op("schedule", &json!({"T": 4, "schedule": "bogus"})).is_err());
    assert!(handle_op("schedule", &json!({"T": "4"})).is_err());
}

#[test]
fn weighting_exact_and_strict() {
    let ab = json!([1.0, 0.5, 0.0]);
    let out = handle_op("weighting", &json!({"t": 1, "alpha_bars": ab})).unwrap();
    approx(&out["lambda"], 1.0);
    let out = handle_op("weighting", &json!({"t": 0, "alpha_bars": ab})).unwrap();
    approx(&out["lambda"], 100.0);
    let out = handle_op("weighting", &json!({"t": 2, "alpha_bars": ab})).unwrap();
    approx(&out["lambda"], 0.01);
    // Via T/cosine schedule (preserved path).
    let out = handle_op("weighting", &json!({"t": 0, "T": 4})).unwrap();
    approx(&out["lambda"], 100.0);
    // Out-of-bounds t panicked on indexing.
    assert!(handle_op("weighting", &json!({"t": 3, "alpha_bars": ab})).is_err());
    assert!(handle_op("weighting", &json!({"t": -1, "alpha_bars": ab})).is_err());
    assert!(handle_op("weighting", &json!({"t": 0, "alpha_bars": []})).is_err());
    // Alpha outside [0,1] rejected, not clamped into validity.
    assert!(handle_op("weighting", &json!({"t": 0, "alpha_bars": [2.0]})).is_err());
    assert!(handle_op("weighting", &json!({"t": 0, "alpha_bars": [-0.5]})).is_err());
}

#[test]
fn add_noise_exact_and_shape() {
    // sqrt(0.25)*2 + sqrt(0.75)*4 = 1 + 3.4641016151377544.
    let out = handle_op(
        "add_noise",
        &json!({"x0": [[2.0]], "t_seq": [1], "alpha_bars": [1.0, 0.25],
                "epsilon": [[4.0]]}),
    )
    .unwrap();
    approx(&out["x_noisy"][0][0], 4.464101615137754);
    assert_eq!(out["epsilon"], json!([[4.0]]));
    // Epsilon rows fewer than x0 panicked on eps[i].
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0], [2.0]], "t_seq": [0, 0], "alpha_bars": [1.0],
                "epsilon": [[0.0]]})
    )
    .is_err());
    // Row-length mismatch was silent zip truncation.
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0, 2.0]], "t_seq": [0], "alpha_bars": [1.0],
                "epsilon": [[0.0]]})
    )
    .is_err());
    // Alpha outside [0,1] was NaN -> JSON null.
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0]], "t_seq": [0], "alpha_bars": [2.0],
                "epsilon": [[0.0]]})
    )
    .is_err());
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0]], "t_seq": [0], "alpha_bars": [-0.5],
                "epsilon": [[0.0]]})
    )
    .is_err());
    // Empty alpha_bars: clean error (was usize underflow in message).
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0]], "t_seq": [0], "alpha_bars": [],
                "epsilon": [[0.0]]})
    )
    .is_err());
    // t out of range already rejected (preserved).
    assert!(handle_op(
        "add_noise",
        &json!({"x0": [[1.0]], "t_seq": [5], "alpha_bars": [1.0],
                "epsilon": [[0.0]]})
    )
    .is_err());
}

#[test]
fn loss_exact_and_shape() {
    // lambda(0.5)=1, diff 3-1=2, loss 4.
    let out = handle_op(
        "loss",
        &json!({"x0": [[0.0]], "eps_pred": [[1.0]], "t_seq": [1],
                "alpha_bars": [1.0, 0.5], "epsilon": [[3.0]]}),
    )
    .unwrap();
    approx(&out["loss"], 4.0);
    // t_seq shorter than x0 panicked on ts[i].
    assert!(handle_op(
        "loss",
        &json!({"x0": [[0.0], [0.0]], "eps_pred": [[1.0], [1.0]], "t_seq": [1],
                "alpha_bars": [1.0, 0.5], "epsilon": [[3.0], [3.0]]})
    )
    .is_err());
    // Epsilon shape mismatch panicked / truncated.
    assert!(handle_op(
        "loss",
        &json!({"x0": [[0.0], [0.0]], "eps_pred": [[1.0], [1.0]], "t_seq": [1, 1],
                "alpha_bars": [1.0, 0.5], "epsilon": [[3.0]]})
    )
    .is_err());
    assert!(handle_op(
        "loss",
        &json!({"x0": [[0.0, 0.0]], "eps_pred": [[1.0, 1.0]], "t_seq": [1],
                "alpha_bars": [1.0, 0.5], "epsilon": [[3.0]]})
    )
    .is_err());
    // t out of bounds panicked in weighting.
    assert!(handle_op(
        "loss",
        &json!({"x0": [[0.0]], "eps_pred": [[1.0]], "t_seq": [9],
                "alpha_bars": [1.0, 0.5], "epsilon": [[3.0]]})
    )
    .is_err());
    // Empty batch: vacuous 0.0 loss rejected.
    assert!(handle_op(
        "loss",
        &json!({"x0": [], "eps_pred": [], "t_seq": [],
                "alpha_bars": [1.0], "epsilon": []})
    )
    .is_err());
    // Overflow loss must reject, not emit JSON null.
    assert!(handle_op(
        "loss",
        &json!({"x0": [[0.0]], "eps_pred": [[0.0]], "t_seq": [1],
                "alpha_bars": [1.0, 0.5], "epsilon": [[1e308]]})
    )
    .is_err());
}

#[test]
fn sample_t_exact_and_strict() {
    let out = handle_op(
        "sample_t",
        &json!({"N": 5, "T": 10, "clean_prefix": 2, "draws": [3, 4, 5]}),
    )
    .unwrap();
    assert_eq!(out["t_seq"], json!([0, 0, 3, 4, 5]));
    let out = handle_op("sample_t", &json!({"N": 3, "T": 10, "draws": [0, 10, 5]})).unwrap();
    assert_eq!(out["t_seq"], json!([0, 10, 5]));
    // Negative N was a huge-allocation panic/abort.
    assert!(handle_op("sample_t", &json!({"N": -1, "T": 10, "draws": []})).is_err());
    assert!(handle_op("sample_t", &json!({"N": 100001, "T": 10, "draws": []})).is_err());
    // Mistyped clean_prefix must not silently become 0.
    assert!(handle_op(
        "sample_t",
        &json!({"N": 3, "T": 10, "clean_prefix": "2", "draws": [1, 2, 3]})
    )
    .is_err());
    // Short draws were silently zero-filled (clean-looking timesteps).
    assert!(handle_op(
        "sample_t",
        &json!({"N": 5, "T": 10, "clean_prefix": 2, "draws": [3]})
    )
    .is_err());
    // Extra draws were silently dropped.
    assert!(handle_op("sample_t", &json!({"N": 2, "T": 10, "draws": [1, 2, 3]})).is_err());
    // Draws outside [0, T] rejected.
    assert!(handle_op("sample_t", &json!({"N": 1, "T": 10, "draws": [11]})).is_err());
    assert!(handle_op("sample_t", &json!({"N": 1, "T": 10, "draws": [-1]})).is_err());
}
