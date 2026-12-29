// Wave4 thin-coverage: ref-algebra had 1 manifest test / 1564 src LOC.
// These exercise the documented formulas + ternary Val propagation.
use ref_algebra::handle_op;
use serde_json::json;

#[test]
fn base_viability_arithmetic_and_break_even() {
    let r = handle_op(
        "base_viability",
        &json!({"rides":10,"fare":5,
        "rent_day":10,"licence_day":5,"labour_day":20,"energy_day":5}),
    )
    .unwrap();
    assert_eq!(r["v_day"]["value"].as_f64().unwrap(), 10.0); // 10*5 - 40
                                                             // break-even is symbolic only: always NotKnown(Unknown), never invented
    assert_eq!(r["rides_break_even"]["kind"], "not_known");
    assert_eq!(r["rides_break_even"]["absence"], "unknown");
}
#[test]
fn base_viability_negative_when_costs_exceed_revenue() {
    let r = handle_op(
        "base_viability",
        &json!({"rides":2,"fare":5,
        "rent_day":10,"licence_day":5,"labour_day":20,"energy_day":5}),
    )
    .unwrap();
    assert_eq!(r["v_day"]["value"].as_f64().unwrap(), -30.0);
}
#[test]
fn tour_score_weighted_sum() {
    let r = handle_op(
        "tour_score",
        &json!({"terms":[
        {"name":"a","weight":0.5,"x":1.0},{"name":"b","weight":0.5,"x":0.0}]}),
    )
    .unwrap();
    let s = r["score"]
        .as_f64()
        .or_else(|| r["score"]["value"].as_f64())
        .unwrap();
    assert!((s - 0.5).abs() < 1e-9, "score={}", r["score"]);
}
#[test]
fn risk_product_and_mitigation() {
    let r = handle_op("risk", &json!({"l":2,"s":3,"e":0.5,"m":0.5})).unwrap();
    let get = |k: &str| r[k].as_f64().or_else(|| r[k]["value"].as_f64()).unwrap();
    assert!((get("r") - 3.0).abs() < 1e-9);
    assert!((get("r_mitigated") - 1.5).abs() < 1e-9);
}
#[test]
fn accumulation_sums_gains_under_cap() {
    let r = handle_op(
        "accumulation",
        &json!({"gains":[1,2],
        "cap_stat":100,"cap_total":100,"ev_unit":"events"}),
    )
    .unwrap();
    let total = r["total"]
        .as_f64()
        .or_else(|| r["total"]["value"].as_f64())
        .unwrap();
    // total = sum(EV_t) = 1 + (1+2) = 4, per formulas.rs
    assert!((total - 4.0).abs() < 1e-9, "total={}", r["total"]);
}
#[test]
fn val_op_known_add_and_unknown_poisons() {
    let r = handle_op("val_op", &json!({"a":2,"b":3,"op":"add","unit":"u"})).unwrap();
    assert_eq!(r["result"]["kind"], "known");
    assert_eq!(r["result"]["value"].as_f64().unwrap(), 5.0);
    // 0 * NotKnown = NotKnown (no zero rescue), kind preserved
    let r = handle_op(
        "val_op",
        &json!({"a":0,
        "b":{"kind":"not_known","absence":"unknown","reason":"no record"},
        "op":"mul","unit":"u"}),
    )
    .unwrap();
    assert_eq!(r["result"]["kind"], "not_known");
    assert_eq!(r["result"]["absence"], "unknown");
}
#[test]
fn val_op_false_beats_unknown_and_div_zero_is_false() {
    let r = handle_op(
        "val_op",
        &json!({
        "a":{"kind":"not_known","absence":"unknown","reason":"u"},
        "b":{"kind":"not_known","absence":"false","reason":"f"},
        "op":"add","unit":"u"}),
    )
    .unwrap();
    assert_eq!(r["result"]["absence"], "false");
    let r = handle_op("val_op", &json!({"a":1,"b":0,"op":"div","unit":"u"})).unwrap();
    assert_eq!(r["result"]["kind"], "not_known");
    assert_eq!(r["result"]["absence"], "false");
}
#[test]
fn unknown_op_and_contracts() {
    assert!(handle_op("nope", &json!({})).is_err());
    let r = handle_op("contracts", &json!({})).unwrap();
    assert_eq!(r["formula_version"], "algebra-primitives-v1");
    assert!(r["contracts"].as_array().unwrap().len() >= 4);
}
