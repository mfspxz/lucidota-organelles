use ref_counterfactual::handle_op;
use serde_json::json;
fn base() -> serde_json::Value {
    json!({"treatment":"t","outcome":"y","data":{"t":[1,1,0,0],"y":[10,12,4,6]}})
}
#[test]
fn unknown_fields_rejected_all_ops() {
    let mut v = base();
    v["extra"] = json!(1);
    assert!(handle_op("estimate", &v).is_err());
    assert!(handle_op("heterogeneous", &v).is_err());
    let mut v = base();
    v["methods"] = json!(["x"]);
    assert!(handle_op("estimate", &v).is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":6.0,"refutation_passed":true,"extra":1})
    )
    .is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":6.0,"refutation_passed":true,"data":{}})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_nonobject_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    for op in ["estimate", "heterogeneous", "refutation"] {
        assert!(handle_op(op, &json!([])).is_err(), "{op}");
    }
}
#[test]
fn caps_rejected() {
    let t: Vec<i64> = (0..100_001).map(|i| i % 2).collect();
    let y: Vec<i64> = vec![1; 100_001];
    assert!(handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y","data":{"t":t,"y":y}})
    )
    .is_err());
}
#[test]
fn padded_identities_rejected() {
    assert!(handle_op(
        "estimate",
        &json!({"treatment":" t ","outcome":"y","data":{" t ":[1,0],"y":[1,2]}})
    )
    .is_err());
    assert!(handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":" y","data":{"t":[1,0]," y":[1,2]}})
    )
    .is_err());
    let mut v = base();
    v["confounders"] = json!([" age"]);
    assert!(handle_op("estimate", &v).is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":6.0,"refutation_passed":true,"methods":[" x"]})
    )
    .is_err());
}
#[test]
fn ci_overflow_and_negzero() {
    // ate finite, spread finite, but ate+spread = inf -> JSON null before.
    assert!(handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[1,1,0,0],"y":[1.7e308,1.7e308,0.0,0.0]}})
    )
    .is_err());
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[1,0],"y":[-0.0,0.0]}}),
    )
    .unwrap();
    assert!(o["ate_estimate"].as_f64().unwrap().is_sign_positive());
    for b in o["ate_confidence_interval"].as_array().unwrap() {
        assert!(b.as_f64().unwrap().is_sign_positive());
    }
}
#[test]
fn defaults_preserved() {
    let o = handle_op("estimate", &base()).unwrap();
    assert_eq!(o["confounders"], json!([]));
    // Confounder named without a data column: preserved semantics.
    let mut v = base();
    v["confounders"] = json!(["age"]);
    assert_eq!(
        handle_op("estimate", &v).unwrap()["confounders"],
        json!(["age"])
    );
    let o = handle_op(
        "refutation",
        &json!({"ate_estimate":null,"refutation_passed":true}),
    )
    .unwrap();
    assert_eq!(o["placebo_treatment"], json!(false));
    assert_eq!(
        handle_op("heterogeneous", &base()).unwrap()["overall"],
        json!(6.0)
    );
}
