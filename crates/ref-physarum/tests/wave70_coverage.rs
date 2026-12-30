//! Wave70: closed schemas, exact-integer bound, optional order, finite update.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_physarum::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let f = handle_op(
        "flux",
        &json!({"conductance":2,"edge_length":1,"pressure_a":3,"pressure_b":1}),
    )
    .unwrap();
    assert_eq!(f["flux"], json!(4.0));
    let u = handle_op("update", &json!({"conductance":2,"q":2})).unwrap();
    assert!((u["conductance"].as_f64().unwrap() - 3.9).abs() < 1e-12);
    let s = handle_op(
        "step",
        &json!({"conductance":2,"edge_length":1,"pressure_a":3,"pressure_b":1}),
    )
    .unwrap();
    assert_eq!(s["flux"], json!(4.0));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[0].input_schema["properties"]
        .get("eps")
        .is_some());
    for f in ["dt", "gain", "decay"] {
        assert!(
            m.contracts[1].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
        assert!(
            m.contracts[2].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn exact_integer_bound_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "flux",
        &json!({"conductance":big,"edge_length":1,"pressure_a":1,"pressure_b":0})
    )
    .is_err());
    assert!(handle_op("update", &json!({"conductance":1,"q":big})).is_err());
    assert!(handle_op("update", &json!({"conductance":1,"q":1,"dt":big})).is_err());
}
#[test]
fn mistyped_optionals_not_masked() {
    let e = handle_op("flux", &json!({"eps":"x"})).unwrap_err();
    assert!(e.message.contains("eps"), "{}", e.message);
    let e = handle_op("update", &json!({"dt":"x"})).unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    let e = handle_op("step", &json!({"gain":"x"})).unwrap_err();
    assert!(e.message.contains("gain"), "{}", e.message);
}
#[test]
fn update_finite_result_not_lost_to_overflow() {
    // c + gain_term - decay_term = 1e308 + 1e308 - 1e308 = 1e308 (finite),
    // but left-to-right addition overflows to inf first.
    let u = handle_op(
        "update",
        &json!({"conductance":1e308,"q":1,"dt":1,"gain":1e308,"decay":1}),
    )
    .unwrap();
    assert_eq!(u["conductance"].as_f64().unwrap(), 1e308);
    // Small c against equal huge gain/decay terms stays c.
    let u = handle_op(
        "update",
        &json!({"conductance":5,"q":1,"dt":1,"gain":1e308,"decay":2e307}),
    )
    .unwrap();
    assert_eq!(u["conductance"].as_f64().unwrap(), 5.0);
}
#[test]
fn guard_zero_terms_and_defaults() {
    let u = handle_op("update", &json!({"conductance":2,"q":9,"dt":0})).unwrap();
    assert_eq!(u["conductance"], json!(2.0));
    let f = handle_op(
        "flux",
        &json!({"conductance":2,"edge_length":1,"pressure_a":1,"pressure_b":1}),
    )
    .unwrap();
    assert!(f["flux"].as_f64().unwrap().is_sign_positive());
    assert_eq!(f["flux"], json!(0.0));
}
