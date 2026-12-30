use ref_jepa::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op(
        "encoder",
        &json!({"x":[1,1],"W_enc":[[1,0],[0,1]],"bogus":1})
    )
    .is_err());
    assert!(
        handle_op(
            "encoder",
            &json!({"x":[1,1],"W_enc":[[1,0],[0,1]],"b_encc":[0,0]})
        )
        .is_err(),
        "typo b_enc silently ignored"
    );
    assert!(
        handle_op(
            "vicreg",
            &json!({"Z1":[[1,0],[0,1]],"Z2":[[1,0],[0,1]],"lambda_variance":1})
        )
        .is_err(),
        "typo lambda_var silently defaulted"
    );
    assert!(handle_op("encoder", &json!([1])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_init_rejected() {
    assert_eq!(
        handle_op("encoderr", &json!({})).unwrap_err().code,
        "not_found"
    );
    assert_eq!(handle_op("init", &json!({})).unwrap_err().code, "rejected");
}
#[test]
fn empty_and_unbounded_rejected() {
    assert!(
        handle_op("encoder", &json!({"x":[],"W_enc":[]})).is_err(),
        "vacuous encoder"
    );
    assert!(
        handle_op("encoder", &json!({"x":[1],"W_enc":[]})).is_err(),
        "empty encoder output"
    );
    assert!(
        handle_op("predictor", &json!({"s_y":[],"z":[],"W_pred":[]})).is_err(),
        "vacuous predictor"
    );
    let w = vec![vec![0.0; 400]; 400];
    assert!(
        handle_op("encoder", &json!({"x":vec![0.0;400],"W_enc":w})).is_err(),
        "160k-element W_enc"
    );
}
#[test]
fn overflow_scaled_or_rejected_not_null() {
    // Huge but finite pre-normalize vector: direction is well defined.
    let v = handle_op("encoder", &json!({"x":[1,1],"W_enc":[[1e308,0],[0,1e308]]})).unwrap();
    let s0 = v["s"][0].as_f64().expect("s[0] must not be null/NaN");
    assert!((s0 - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12, "{s0}");
    // Matvec itself overflows: reject, never null.
    assert!(handle_op("encoder", &json!({"x":[1,1],"W_enc":[[1e308,1e308],[0,1]]})).is_err());
    // Wave79: variance overflow had a finite hinge term (scaled
    // fallback); genuine matvec overflow above stays rejected.
    let v = handle_op(
        "vicreg",
        &json!({"Z1":[[1e308,0],[-1e308,0]],"Z2":[[1,0],[0,1]]}),
    )
    .unwrap();
    assert!(v["loss"].as_f64().unwrap().is_finite());
    assert!(
        handle_op(
            "collapse_check",
            &json!({"W_enc":[[1e308,0],[0,1]],"X_samples":[[1,0],[0,1]]})
        )
        .is_ok(),
        "collapse with scaled encoder finite"
    );
}
#[test]
fn negative_zero_and_lambda_overflow() {
    let v = handle_op("encoder", &json!({"x":[-0.0],"W_enc":[[1]]})).unwrap();
    assert!(
        !v["s"][0].as_f64().unwrap().is_sign_negative(),
        "-0.0 encoder output"
    );
    assert!(
        handle_op(
            "vicreg",
            &json!({"Z1":[[1,0],[0,1]],"Z2":[[1,0],[0,1]],"lambda_var":1e308})
        )
        .is_err(),
        "lambda*var_loss overflow to null"
    );
    assert!(
        handle_op(
            "vicreg",
            &json!({"Z1":[[1,0],[0,1]],"Z2":[[1,0],[0,1]],"lambda_var":1e9})
        )
        .is_err(),
        "unbounded lambda"
    );
}
#[test]
fn vicreg_work_capped_valid_preserved() {
    let z = vec![vec![0.0; 300]; 200];
    assert!(
        handle_op("vicreg", &json!({"Z1":z,"Z2":vec![vec![0.0;300];200]})).is_err(),
        "cov d^2*batch work cap"
    );
    let v = handle_op("encoder", &json!({"x":[1,1],"W_enc":[[3,0],[0,4]]})).unwrap();
    assert!((v["s"][0].as_f64().unwrap() - 0.6).abs() < 1e-12);
}
