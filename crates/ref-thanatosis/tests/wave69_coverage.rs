//! Wave69: closed schemas, exact values, optional ordering, direct API.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_thanatosis::{acceptance, cooling, handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let a = handle_op("acceptance", &json!({"delta_e":1,"temperature":1})).unwrap();
    assert_eq!(a["probability"], json!(0.36787944117144233));
    let c = handle_op("cooling", &json!({"k":2,"t0":8,"alpha":0.5})).unwrap();
    assert_eq!(c["temperature"], json!(2.0));
    let d = handle_op("decide", &json!({"delta_e":0,"k":0,"seed":0})).unwrap();
    assert_eq!(d["accept"], json!(true));
    assert_eq!(d["dormant"], json!(false));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in ["k", "t0", "alpha"] {
        assert!(m.contracts[1].input_schema["properties"].get(f).is_some());
    }
    for f in ["delta_e", "k", "t0", "alpha", "seed", "dormancy_floor"] {
        assert!(m.contracts[2].input_schema["properties"].get(f).is_some());
    }
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("acceptance", &json!({"delta_e":big,"temperature":1})).is_err());
    assert!(handle_op("acceptance", &json!({"delta_e":1,"temperature":big})).is_err());
    assert!(handle_op("cooling", &json!({"k":0,"t0":big})).is_err());
    assert!(handle_op(
        "decide",
        &json!({"delta_e":0,"k":0,"seed":1,"dormancy_floor":big})
    )
    .is_err());
}
#[test]
fn mistyped_optionals_not_masked_by_required() {
    let e = handle_op("cooling", &json!({"alpha":"x"})).unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
    let e = handle_op("decide", &json!({"dormancy_floor":"x"})).unwrap_err();
    assert!(e.message.contains("dormancy_floor"), "{}", e.message);
    let e = handle_op("decide", &json!({"t0":"x"})).unwrap_err();
    assert!(e.message.contains("t0"), "{}", e.message);
}
#[test]
fn direct_api_non_finite_fail_closed() {
    // Public direct API must not yield NaN/inf probabilities or temperatures.
    assert_eq!(acceptance(f64::NAN, 1.0), 0.0);
    assert_eq!(acceptance(-1.0, f64::NAN), 0.0);
    assert_eq!(acceptance(f64::INFINITY, f64::INFINITY), 0.0);
    assert_eq!(acceptance(1.0, -1.0), 0.0);
    assert!(cooling(0, f64::INFINITY, 0.5).is_err());
    assert!(cooling(0, 1.0, f64::NAN).is_err());
    assert!(cooling(0, f64::NAN, 0.5).is_err());
}
#[test]
fn guard_defaults_and_boundaries() {
    // Absent t0/alpha/dormancy_floor keep 1.0 / 0.95 / 0.05 defaults.
    let c = handle_op("cooling", &json!({"k":1})).unwrap();
    assert_eq!(c["temperature"], json!(0.95));
    let d = handle_op("decide", &json!({"delta_e":1,"k":100,"seed":42})).unwrap();
    assert_eq!(d["dormant"], json!(true));
    let c = handle_op("cooling", &json!({"k":0,"t0":3,"alpha":0})).unwrap();
    assert_eq!(c["temperature"], json!(3.0));
}
