use ref_diffusion::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("schedule", &json!({"T":4,"bogus":1})).is_err());
    // Typo'd clean_prefix silently defaulted to 0.
    assert!(handle_op(
        "sample_t",
        &json!({"N":3,"T":10,"clean_prefixx":2,"draws":[1,2,3]})
    )
    .is_err());
    assert!(handle_op("schedule", &json!([4])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_weighting_ignored_t() {
    assert_eq!(
        handle_op("schedul", &json!({})).unwrap_err().code,
        "not_found"
    );
    // Both alpha_bars and T: T silently ignored, even mistyped.
    assert!(handle_op("weighting", &json!({"t":0,"alpha_bars":[0.5],"T":"bogus"})).is_err());
    assert!(handle_op("weighting", &json!({"t":0,"alpha_bars":[0.5],"T":4})).is_err());
}
#[test]
fn vacuous_empty_inputs_rejected() {
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[],"t_seq":[],"alpha_bars":[1.0],"epsilon":[]})
    )
    .is_err());
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[]],"t_seq":[0],"alpha_bars":[1.0],"epsilon":[[]]})
    )
    .is_err());
    // Zero-dim rows: vacuous 0.0 loss.
    assert!(handle_op(
        "loss",
        &json!({"x0":[[]],"eps_pred":[[]],"t_seq":[0],
                "alpha_bars":[1.0],"epsilon":[[]]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let ab = vec![0.5; 100_001];
    assert!(handle_op("weighting", &json!({"t":0,"alpha_bars":ab})).is_err());
    // Matrix elements > 100k.
    let x0 = vec![vec![0.0; 400]; 400];
    assert!(handle_op(
        "add_noise",
        &json!({"x0":x0,"t_seq":vec![0;400],"alpha_bars":[1.0],
                "epsilon":vec![vec![0.0;400];400]})
    )
    .is_err());
    let ts = vec![0; 100_001];
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[0.0]],"t_seq":ts,"alpha_bars":[1.0],"epsilon":[[0.0]]})
    )
    .is_err());
}
#[test]
fn mistyped_and_padded_inputs_rejected() {
    // Padded schedule kind was already rejected; keep proving it.
    assert!(handle_op("schedule", &json!({"T":4,"schedule":" cosine"})).is_err());
    // Float timesteps / draws must not be coerced.
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[1.0]],"t_seq":[0.0],"alpha_bars":[1.0],"epsilon":[[0.0]]})
    )
    .is_err());
    // sample_t T beyond schedule cap: draws validated against a T no
    // schedule could produce.
    assert!(handle_op("sample_t", &json!({"N":1,"T":100001,"draws":[100001]})).is_err());
}
#[test]
fn neg_zero_and_valid_semantics_preserved() {
    // sqrt(1)*(-0) + sqrt(0)*(-0) was -0.0; epsilon passthrough -0.0.
    let out = handle_op(
        "add_noise",
        &json!({"x0":[[-0.0]],"t_seq":[0],"alpha_bars":[1.0],"epsilon":[[-0.0]]}),
    )
    .unwrap();
    assert_eq!(out["x_noisy"].to_string(), "[[0.0]]");
    assert_eq!(out["epsilon"].to_string(), "[[0.0]]");
    // Absent schedule / clean_prefix defaults preserved.
    let out = handle_op("sample_t", &json!({"N":2,"T":10,"draws":[1,2]})).unwrap();
    assert_eq!(out["t_seq"], json!([1, 2]));
    let out = handle_op("weighting", &json!({"t":0,"T":4})).unwrap();
    assert_eq!(out["lambda"], json!(100.0));
}
