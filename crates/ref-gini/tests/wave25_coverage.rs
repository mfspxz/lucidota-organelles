use ref_gini::{gini_coefficient, handle_op};
use serde_json::json;
#[test]
fn exact_values() {
    assert_eq!(
        handle_op("gini", &json!({"values":[1,2,3,4]})).unwrap()["gini"],
        json!(0.25)
    );
    assert_eq!(gini_coefficient(&[0.0, 0.0, 0.0, 10.0]).unwrap(), 0.75);
    assert_eq!(gini_coefficient(&[0.0, 10.0]).unwrap(), 0.5);
    assert_eq!(gini_coefficient(&[5.0, 5.0, 5.0]).unwrap(), 0.0);
}
#[test]
fn empty_zero_single_preserved() {
    assert_eq!(gini_coefficient(&[]).unwrap(), 0.0);
    assert_eq!(gini_coefficient(&[0.0, 0.0]).unwrap(), 0.0);
    assert_eq!(gini_coefficient(&[7.0]).unwrap(), 0.0);
    assert_eq!(
        handle_op("gini", &json!({"values":[]})).unwrap()["n"],
        json!(0)
    );
}
#[test]
fn negatives_rejected_even_when_total_zero() {
    assert!(gini_coefficient(&[-1.0, 1.0]).is_err());
    assert!(gini_coefficient(&[-5.0, 5.0]).is_err());
    assert!(handle_op("gini", &json!({"values":[-1,2]})).is_err());
}
#[test]
fn huge_values_finite_not_null() {
    assert_eq!(gini_coefficient(&[1e308, 1e308]).unwrap(), 0.0);
    assert_eq!(gini_coefficient(&[0.0, 1e308]).unwrap(), 0.5);
    // unscaled numerator 2*1e308 overflows to inf, inf/inf = NaN
    let g = gini_coefficient(&[0.0, 8e307, 1e308]).unwrap();
    assert!(g.is_finite() && (0.0..1.0).contains(&g), "{g}");
    let v = handle_op("gini", &json!({"values":[1e308,1e308]})).unwrap();
    assert!(v["gini"].is_number());
}
#[test]
fn mistyped_and_unknown_rejected() {
    for bad in [
        json!({"values":[1,"2"]}),
        json!({"values":[true,2]}),
        json!({"values":"x"}),
        json!({}),
    ] {
        assert!(handle_op("gini", &bad).is_err(), "{bad}");
    }
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(gini_coefficient(&[f64::NAN, 1.0]).is_err());
    assert!(gini_coefficient(&[f64::INFINITY]).is_err());
}
#[test]
fn unbounded_rejected() {
    let big = json!({"values": vec![0.0; 1_000_001]});
    assert!(handle_op("gini", &big).is_err());
}
