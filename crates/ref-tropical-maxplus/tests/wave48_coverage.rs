use ref_tropical_maxplus::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1]],"B":[[2]],"coeffs":[0],"x":[1],"bogus":1})
    )
    .is_err());
    // Nested layer unknown fields.
    assert!(handle_op(
        "network_eval",
        &json!({"x":[1],"layers":[{"W":[[0]],"b":[0],"bogus":1}]})
    )
    .is_err());
    assert!(handle_op("t_ops", &json!([1])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_vacuous_rejected() {
    assert_eq!(handle_op("t_op", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("t_ops", &json!({"A":[],"B":[],"coeffs":[],"x":[]})).is_err());
    // Empty layers / empty x: vacuous identity output.
    assert!(handle_op("network_eval", &json!({"x":[1],"layers":[]})).is_err());
    assert!(handle_op("network_eval", &json!({"x":[],"layers":[{"W":[],"b":[]}]})).is_err());
    assert!(handle_op("linear_regions", &json!({"W":[],"b":[],"x_range":[-1,1]})).is_err());
}
#[test]
fn unbounded_and_quadratic_work_capped() {
    // Matrix elements > 100k.
    let a = vec![vec![0.0; 400]; 400];
    assert!(handle_op(
        "t_ops",
        &json!({"A":a,"B":vec![vec![0.0;400];400],"coeffs":[0],"x":[1]})
    )
    .is_err());
    // linear_regions pairwise scan: W=4000 -> ~8M pairs.
    let w = vec![1.0; 4000];
    assert!(handle_op(
        "linear_regions",
        &json!({"W":w,"b":vec![0.0;4000],"x_range":[-1,1]})
    )
    .is_err());
    // Layers count capped.
    let layers: Vec<_> = (0..100_001).map(|_| json!({"W":[[0]],"b":[0]})).collect();
    assert!(handle_op("network_eval", &json!({"x":[1],"layers":layers})).is_err());
    // Polyval work coeffs*x > 10M.
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1]],"B":[[2]],"coeffs":vec![0.0;4000],"x":vec![1.0;4000]})
    )
    .is_err());
}
#[test]
fn overflow_not_null_minus_inf() {
    // +inf overflow serialized as null, indistinguishable from -inf.
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1e308]],"B":[[1e308]],"coeffs":[0],"x":[1]})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1]],"B":[[2]],"coeffs":[1e308,1e308],"x":[1e308]})
    )
    .is_err());
    // Network output overflow -> JSON null.
    assert!(handle_op(
        "network_eval",
        &json!({"x":[1e308],"layers":[{"W":[[1e308]],"b":[0]}]})
    )
    .is_err());
}
#[test]
fn neg_zero_normalized() {
    let out = handle_op(
        "t_ops",
        &json!({"A":[[-0.0]],"B":[[-0.0]],"coeffs":[-0.0],"x":[0]}),
    )
    .unwrap();
    assert_eq!(out["t_add"].to_string(), "[0.0]");
    assert_eq!(out["t_polyval"].to_string(), "[0.0]");
    let out = handle_op(
        "linear_regions",
        &json!({"W":[1],"b":[-0.0],"x_range":[-1,1]}),
    )
    .unwrap();
    assert_eq!(out["breakpoints"].to_string(), "[0.0]");
}
#[test]
fn valid_semantics_preserved() {
    // null = -inf encoding preserved in both directions.
    let out = handle_op(
        "t_ops",
        &json!({"A":[[null]],"B":[[2]],"coeffs":[null],"x":[1]}),
    )
    .unwrap();
    assert_eq!(out["t_add"], json!([2.0]));
    assert_eq!(out["t_mul"], json!([null]));
    assert_eq!(out["t_polyval"], json!([null]));
    // verify_bound false on overflow-scale output, not an error.
    let out = handle_op(
        "verify_bound",
        &json!({"layers":[{"W":[[1e308]],"b":[0]}],
                "x_min":0,"x_max":1,"y_bound":10}),
    )
    .unwrap();
    assert_eq!(out["within_bound"], json!(false));
}
