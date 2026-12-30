//! Wave70: closed schemas, exact-integer bound, optional order, finite rate limit.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_poikilotherm::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let k = handle_op("c_to_k", &json!({"celsius":25})).unwrap();
    assert_eq!(k["kelvin"], json!(298.15));
    let r = handle_op("rate", &json!({"temp_k":298.15})).unwrap();
    assert!(r["rate"].as_f64().unwrap() > 0.0);
    let a = handle_op("activity", &json!({"temp_c":25})).unwrap();
    let act = a["activity"].as_f64().unwrap();
    assert!((0.0..=1.0).contains(&act));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in [
        "rho_25",
        "delta_h_activation",
        "t_low",
        "t_high",
        "delta_h_low",
        "delta_h_high",
        "r_cal",
    ] {
        assert!(
            m.contracts[0].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
    for f in ["low_c", "high_c", "samples", "rho_25", "r_cal"] {
        assert!(
            m.contracts[1].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn exact_integer_bound_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("c_to_k", &json!({"celsius":big})).is_err());
    assert!(handle_op("rate", &json!({"temp_k":big})).is_err());
    assert!(handle_op("rate", &json!({"temp_k":298.15,"rho_25":big})).is_err());
    assert!(handle_op("activity", &json!({"temp_c":big})).is_err());
}
#[test]
fn mistyped_optionals_not_masked() {
    let e = handle_op("rate", &json!({"rho_25":"x"})).unwrap_err();
    assert!(e.message.contains("rho_25"), "{}", e.message);
    let e = handle_op("activity", &json!({"samples":"x"})).unwrap_err();
    assert!(e.message.contains("samples"), "{}", e.message);
    let e = handle_op("activity", &json!({"temp_c":25,"samples":1,"rho_25":"x"})).unwrap_err();
    assert!(e.message.contains("rho_25"), "{}", e.message);
}
#[test]
fn rate_finite_limit_not_lost_to_inf_over_inf() {
    // temp_k -> 0 with negative activation enthalpy: numerator and the
    // low-temperature denominator term both overflow, but the true
    // ratio tends to 0 (denominator exponent dominates).
    let r = handle_op(
        "rate",
        &json!({"temp_k":1e-308,"delta_h_activation":-12000}),
    )
    .unwrap();
    assert_eq!(r["rate"], json!(0.0));
    // When the activation exponent dominates instead, still rejected.
    assert!(handle_op(
        "rate",
        &json!({"temp_k":1e-308,"delta_h_activation":-100000})
    )
    .is_err());
}
#[test]
fn guard_defaults_and_absolute_zero() {
    let z = handle_op("c_to_k", &json!({"celsius":-273.15})).unwrap();
    assert!(z["kelvin"].as_f64().unwrap().is_sign_positive());
    assert_eq!(z["kelvin"], json!(0.0));
    let r = handle_op("rate", &json!({"temp_k":298.15,"rho_25":0})).unwrap();
    assert_eq!(r["rate"], json!(0.0));
}
