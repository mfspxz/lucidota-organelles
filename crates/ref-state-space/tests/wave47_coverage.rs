use ref_state_space::handle_op;
use serde_json::json;
fn ssm() -> serde_json::Value {
    json!({"A": [[1]], "B": [[1]], "C": [[1]]})
}
#[test]
fn unknown_fields_and_typos_rejected() {
    let mut inp = ssm();
    inp["h"] = json!([0]);
    inp["x"] = json!([1]);
    inp["bogus"] = json!(1);
    assert!(handle_op("step", &inp).is_err());
    let mut inp = ssm();
    inp["x_seq"] = json!([[1]]);
    inp["toll"] = json!(1.0);
    assert!(
        handle_op("verify_duality", &inp).is_err(),
        "typo tol silently defaulted"
    );
    assert!(handle_op("step", &json!([1])).is_err(), "non-object");
    // h0 is not a step field.
    let mut inp = ssm();
    inp["h"] = json!([0]);
    inp["x"] = json!([1]);
    inp["h0"] = json!([0]);
    assert!(handle_op("step", &inp).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("stepp", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn overflow_rejected_not_null() {
    // h_new/y overflow to inf -> JSON null.
    assert!(handle_op(
        "step",
        &json!({"h": [1e308], "x": [1e308],
                "A": [[1e308]], "B": [[1]], "C": [[1]]})
    )
    .is_err());
    // Sequential state explodes over steps.
    assert!(handle_op(
        "sequential",
        &json!({"x_seq": [[1e308], [1e308]],
                "A": [[1e308]], "B": [[1]], "C": [[1]]})
    )
    .is_err());
    // Semiseparable product overflow.
    assert!(handle_op(
        "semiseparable",
        &json!({"A_seq": [[[1]], [[1]]],
                "B_seq": [[[1e308]], [[1]]],
                "C_seq": [[[1e308]], [[1]]]})
    )
    .is_err());
}
#[test]
fn verify_duality_overflow_not_passed() {
    // Both forms overflow to inf; inf-inf=NaN, f64::max dropped NaN,
    // max_err reported 0 and passed=true on garbage.
    let out = handle_op(
        "verify_duality",
        &json!({"x_seq": [[1e308], [1e308]],
                "A": [[1e308]], "B": [[1]], "C": [[1]]}),
    );
    assert!(out.is_err(), "overflow duality must reject, got {out:?}");
}
#[test]
fn unbounded_inputs_capped() {
    // Semiseparable work t^3-ish: t=400 scalar steps.
    let a: Vec<_> = (0..400).map(|_| json!([[1]])).collect();
    assert!(handle_op(
        "semiseparable",
        &json!({"A_seq": a, "B_seq": a, "C_seq": a})
    )
    .is_err());
    // Sequential work steps*state^2 > 10M: 3000 steps, state 100.
    let ident: Vec<Vec<f64>> = (0..100)
        .map(|i| (0..100).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    let b: Vec<Vec<f64>> = (0..100).map(|_| vec![1.0]).collect();
    let x: Vec<Vec<f64>> = (0..3_000).map(|_| vec![1.0]).collect();
    assert!(handle_op(
        "sequential",
        &json!({"x_seq": x, "A": ident, "B": b, "C": [vec![1.0; 100]]})
    )
    .is_err());
    // Matrix elements > 100k in step.
    let big: Vec<Vec<f64>> = (0..400).map(|_| vec![0.0; 400]).collect();
    assert!(handle_op(
        "step",
        &json!({"h": vec![0.0; 400], "x": [1], "A": big,
                "B": vec![vec![1.0]; 400], "C": [vec![1.0; 400]]})
    )
    .is_err());
}
#[test]
fn neg_zero_and_valid_semantics_preserved() {
    let out = handle_op(
        "step",
        &json!({"h": [-0.0], "x": [-0.0],
                "A": [[1]], "B": [[1]], "C": [[-1]]}),
    )
    .unwrap();
    assert_eq!(out["h_new"].to_string(), "[0.0]");
    assert_eq!(out["y"].to_string(), "[0.0]");
    // Absent tol/h0 defaults preserved; duality passes on sane input.
    let mut inp = ssm();
    inp["x_seq"] = json!([[1], [2], [3]]);
    let out = handle_op("verify_duality", &inp).unwrap();
    assert_eq!(out["passed"], json!(true));
    assert_eq!(out["max_err"].to_string(), "0.0");
}
