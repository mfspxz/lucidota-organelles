//! Wave71: closed schemas, exact-integer bound, overflow-safe stats, order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_counterfactual::{handle_op, manifest};
use serde_json::json;
fn base() -> serde_json::Value {
    json!({"treatment":"t","outcome":"y","data":{"t":[1,1,0,0],"y":[10,12,4,6]}})
}
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("estimate", &base()).unwrap();
    assert_eq!(o["ate_estimate"], 6.0);
    assert_eq!(o["confounders"], json!([]));
    let r = handle_op(
        "refutation",
        &json!({"ate_estimate":6.0,"refutation_passed":true}),
    )
    .unwrap();
    assert_eq!(r["placebo_treatment"], true);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[0].input_schema["properties"]
        .get("confounders")
        .is_some());
    assert!(m.contracts[2].input_schema["properties"]
        .get("methods")
        .is_some());
}
#[test]
fn exact_integer_bound_not_rounded() {
    let big = 9007199254740993u64;
    let mut v = base();
    v["data"]["y"] = json!([big, 12, 4, 6]);
    assert!(handle_op("estimate", &v).is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":big,"refutation_passed":true})
    )
    .is_err());
}
#[test]
fn intermediate_overflow_keeps_finite_estimate() {
    // Treated mean of 1e308,-1e308 is 0; pstdev(y) ~7.07e307, both finite.
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[1,1,0,0],"y":[1e308,-1e308,0.0,0.0]}}),
    )
    .unwrap();
    assert_eq!(o["ate_estimate"], 0.0);
    let ci = o["ate_confidence_interval"].as_array().unwrap();
    for b in ci {
        assert!(b.as_f64().unwrap().is_finite());
    }
    assert!((ci[1].as_f64().unwrap() / 7.071067811865475e307 - 1.0).abs() < 1e-9);
}
#[test]
fn optionals_first_and_identities_bounded() {
    let e = handle_op("estimate", &json!({"confounders":"age"})).unwrap_err();
    assert!(e.message.contains("confounders"), "{}", e.message);
    let e = handle_op("refutation", &json!({"methods":"x"})).unwrap_err();
    assert!(e.message.contains("methods"), "{}", e.message);
    let long = "x".repeat(4097);
    let mut v = base();
    v["treatment"] = json!(long.clone());
    v["data"][&long] = json!([1, 1, 0, 0]);
    assert!(handle_op("estimate", &v).is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":1,"refutation_passed":true,"methods":[long]})
    )
    .is_err());
    let mut v = base();
    v["confounders"] = json!(["x".repeat(4097)]);
    assert!(handle_op("estimate", &v).is_err());
}
#[test]
fn guard_arm_swap_negates_ate() {
    let mut v = base();
    v["data"]["t"] = json!([0, 0, 1, 1]);
    assert_eq!(handle_op("estimate", &v).unwrap()["ate_estimate"], -6.0);
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y","data":{"t":[1,1],"y":[1,2]}}),
    )
    .unwrap();
    assert_eq!(o["ate_estimate"], json!(null));
}
