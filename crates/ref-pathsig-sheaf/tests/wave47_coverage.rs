use ref_pathsig_sheaf::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("energy", &json!({"xi": [1], "M": [[1]], "bogus": 1})).is_err());
    assert!(
        handle_op("energy", &json!({"xi": [1], "M": [[1]], "betta": 2})).is_err(),
        "typo beta silently defaulted"
    );
    assert!(
        handle_op("lead_lag", &json!([[0, 0]])).is_err(),
        "non-object"
    );
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("energyy", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn vacuous_empty_inputs_rejected() {
    // Empty xi with zero-width M rows produced energy 0 / softmax [1].
    assert!(handle_op("energy", &json!({"xi": [], "M": [[]]})).is_err());
    assert!(handle_op("lead_lag", &json!({"path": [[]]})).is_err());
    assert!(handle_op("signature", &json!({"path": [[], []]})).is_err());
    // Empty path preserved (pre-existing wave9 semantics).
    let out = handle_op("lead_lag", &json!({"path": []})).unwrap();
    assert_eq!(out["path"], json!([]));
}
#[test]
fn hybrid_update_dimension_mismatch_not_truncated() {
    // sig0 has length 2*path_dim=2; section length 3: dot silently
    // zipped/truncated and updated all 3 entries with a partial dot.
    assert!(handle_op(
        "hybrid_update",
        &json!({"section": [1, 2, 3], "M": [[1, 0, 0]],
                "path": [[0], [1]]})
    )
    .is_err());
    // Matching shape still works: path_dim 1 -> section length 2.
    let out = handle_op(
        "hybrid_update",
        &json!({"section": [1, 2], "M": [[1, 0]], "path": [[0], [1]]}),
    )
    .unwrap();
    assert!(out["section"].as_array().unwrap().len() == 2);
}
#[test]
fn unbounded_inputs_capped() {
    // signature work path_len * d^2 > 10M.
    let path: Vec<Vec<f64>> = (0..2_000).map(|_| vec![0.0; 100]).collect();
    assert!(handle_op("signature", &json!({"path": path})).is_err());
    // Matrix elements > 100k.
    let m: Vec<Vec<f64>> = (0..400).map(|_| vec![0.0; 400]).collect();
    assert!(handle_op("energy", &json!({"xi": vec![0.0; 400], "M": m})).is_err());
    let dims = vec![1; 100_001];
    assert!(handle_op(
        "validate_restriction",
        &json!({"node_dims": dims, "edge": [0, 1],
                "src_map": [[1]], "dst_map": [[1]]})
    )
    .is_err());
}
#[test]
fn overflow_rejected_not_null_and_neg_zero() {
    // Scores overflow: energy/softmax/lse became inf/NaN -> JSON null.
    assert!(handle_op("energy", &json!({"xi": [1e308], "M": [[1e308]]})).is_err());
    // Tiny beta with 2 rows: ln(2)/beta term overflows.
    assert!(handle_op(
        "energy",
        &json!({"xi": [1], "M": [[1], [1]], "beta": 1e-310})
    )
    .is_err());
    // Signature increments overflow.
    assert!(handle_op("signature", &json!({"path": [[-1e308], [1e308]]})).is_err());
    // -0.0 level1 normalized to 0.0.
    let out = handle_op("signature", &json!({"path": [[0.0], [-0.0]]})).unwrap();
    assert_eq!(out["level1"].to_string(), "[0.0]");
    assert_eq!(out["signature_level1"].to_string(), "[0.0]");
}
