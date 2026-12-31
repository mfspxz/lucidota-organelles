use ref_algebra::domains::{Fraction, NonNegative, Ordinal};
use ref_algebra::handle_op;
use serde_json::{json, Value};
#[test]
fn valid_formulas_preserved() {
    let out = handle_op("base_viability", &json!({"rides":10,"fare":20,"rent_day":50,"licence_day":10,"labour_day":30,"energy_day":10})).unwrap();
    assert_eq!(out["v_day"]["value"], json!(100.0));
    let out = handle_op("val_op", &json!({"a":1,"b":2,"op":"add","unit":"unit"})).unwrap();
    assert_eq!(out["result"]["value"], json!(3.0));
}
#[test]
fn manifest_schemas_declare_properties_and_checked_in_matches() {
    let m = ref_algebra::manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        let props = c.input_schema["properties"]
            .as_object()
            .unwrap_or_else(|| panic!("{} schema declares no properties", c.op));
        for req in c.input_schema["required"].as_array().unwrap() {
            assert!(
                props.contains_key(req.as_str().unwrap()),
                "{} missing property {req}",
                c.op
            );
        }
    }
    // Checked-in manifest equals manifest() (parsed equality: key
    // order depends on serde_json preserve_order unification).
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/algebra.v1.json");
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(on_disk, serde_json::to_value(&m).unwrap());
}
#[test]
fn domain_newtypes_cannot_be_deserialized_out_of_domain() {
    assert!(serde_json::from_value::<Fraction>(json!(1.5)).is_err());
    assert!(serde_json::from_value::<Fraction>(json!(-0.1)).is_err());
    assert!(serde_json::from_value::<Ordinal>(json!(0)).is_err());
    assert!(serde_json::from_value::<Ordinal>(json!(6)).is_err());
    assert!(serde_json::from_value::<NonNegative>(json!(-1)).is_err());
    assert_eq!(
        serde_json::from_value::<Fraction>(json!(0.5))
            .unwrap()
            .get(),
        0.5
    );
    assert_eq!(
        serde_json::from_value::<Ordinal>(json!(3)).unwrap().get(),
        3
    );
}
#[test]
fn intermediate_overflow_keeps_finite_capped_and_difference_results() {
    // EV: min(cap, 1e308 + 1e308) is the cap, not overflow-unknown.
    let out = handle_op(
        "accumulation",
        &json!({
        "gains":[1e308, 1e308], "cap_stat":10, "cap_total":100, "ev_unit":"events"}),
    )
    .unwrap();
    assert_eq!(out["series"][0]["value"], json!(10.0), "{out}");
    assert_eq!(out["series"][1]["value"], json!(10.0));
    assert_eq!(out["total"]["value"], json!(20.0));
    assert_eq!(out["cap_check"], json!("pass"));
    assert_eq!(out["steps_capped"], json!(2));
    // V_day: 2*1e308 - 1.7e308 = 3e307, finite, not overflow-unknown.
    let out = handle_op(
        "base_viability",
        &json!({
        "rides":2,"fare":1e308,"rent_day":1.7e308,"licence_day":0,"labour_day":0,"energy_day":0}),
    )
    .unwrap();
    let v = out["v_day"]["value"]
        .as_f64()
        .unwrap_or_else(|| panic!("{out}"));
    assert!((v / 3e307 - 1.0).abs() < 1e-12, "{v}");
}
#[test]
fn unit_mismatch_add_sub_min_rejected() {
    let a = json!({"kind":"known","value":1,"unit":"CAD"});
    let b = json!({"kind":"known","value":2,"unit":"USD"});
    for op in ["add", "sub", "min"] {
        assert!(
            handle_op("val_op", &json!({"a":a,"b":b,"op":op,"unit":"CAD"})).is_err(),
            "{op}"
        );
    }
    // Plain numbers take the stated unit (pinned wave4 semantics).
    assert!(handle_op("val_op", &json!({"a":1,"b":2,"op":"add","unit":"CAD"})).is_ok());
    // Matching units still compute.
    let out = handle_op(
        "val_op",
        &json!({"a":a,"b":{"kind":"known","value":2,"unit":"CAD"},"op":"add","unit":"CAD"}),
    )
    .unwrap();
    assert_eq!(out["result"]["value"], json!(3.0));
}
#[test]
fn provenance_budget_reason_bounds_and_echoes() {
    // Provenance detail cloned into every gain input: total budget.
    let gains: Vec<Value> = (0..100).map(|_| json!(1)).collect();
    assert!(handle_op(
        "accumulation",
        &json!({
        "gains":gains, "cap_stat":10, "cap_total":10000, "ev_unit":"events",
        "provenance":{"state":"claimed","source":"s","detail":"d".repeat(20_000)}})
    )
    .is_err());
    // NotKnown reason unbounded / control-laden.
    assert!(handle_op(
        "val_op",
        &json!({
        "a":{"kind":"not_known","absence":"unknown","reason":"r".repeat(100_000)},
        "b":1,"op":"add","unit":"unit"})
    )
    .is_err());
    assert!(handle_op(
        "val_op",
        &json!({
        "a":{"kind":"not_known","absence":"unknown","reason":"bad\nreason"},
        "b":1,"op":"add","unit":"unit"})
    )
    .is_err());
    // Invisible-padded scenario label.
    assert!(handle_op("contracts", &json!({})).is_ok());
    assert!(handle_op(
        "base_viability",
        &json!({
        "rides":1,"fare":1,"rent_day":0,"licence_day":0,"labour_day":0,"energy_day":0,
        "scenario":"\u{feff}batch"})
    )
    .is_err());
    // Unknown op/val_op echoes bounded and masked.
    let op = format!("{}\nINJECT", "x".repeat(5000));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(e.message.len() < 200 && !e.message.contains('\n'));
    let e = handle_op("val_op", &json!({"a":1,"b":2,"op":op,"unit":"unit"})).unwrap_err();
    assert!(e.message.len() < 200 && !e.message.contains('\n'));
}
