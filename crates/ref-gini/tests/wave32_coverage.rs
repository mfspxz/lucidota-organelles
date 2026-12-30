// Wave32: ref-gini was 7-test (187 LOC).
use ref_gini::{gini_coefficient, handle_op};
use serde_json::json;
#[test]
fn exact_new_values() {
    // [1..5]: numerator 20, n*total=75
    assert!((gini_coefficient(&[1.0, 2.0, 3.0, 4.0, 5.0]).unwrap() - 20.0 / 75.0).abs() < 1e-15);
    assert!((gini_coefficient(&[0.0, 1e308, 1e308]).unwrap() - 1.0 / 3.0).abs() < 1e-15);
}
#[test]
fn tiny_scale_not_underflowed() {
    // scale-invariant: same as [1,2,3] = 2/9, even at subnormal-adjacent scale
    let g = gini_coefficient(&[1e-320, 2e-320, 3e-320]).unwrap();
    assert!((g - 2.0 / 9.0).abs() < 1e-12, "{g}");
    assert_eq!(gini_coefficient(&[0.0, 5e-324]).unwrap(), 0.5);
}
#[test]
fn result_in_range_equal_values_zero() {
    for n in [2usize, 3, 7, 100, 999, 4096] {
        let g = gini_coefficient(&vec![0.1; n]).unwrap();
        assert!((0.0..1e-12).contains(&g), "n={n} g={g}");
    }
    let g = gini_coefficient(&[0.0, 0.0, 0.0, 1.0]).unwrap();
    assert!((g - 0.75).abs() < 1e-15 && g <= 0.75);
}
#[test]
fn non_object_and_unknown_op() {
    assert!(handle_op("gini", &json!([[1, 2]])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn negative_zero_and_zeros_preserved() {
    assert_eq!(gini_coefficient(&[-0.0, -0.0]).unwrap(), 0.0);
    assert_eq!(gini_coefficient(&[-0.0, 10.0]).unwrap(), 0.5);
    let r = handle_op("gini", &json!({"values":[0,0,10]})).unwrap();
    assert!((r["gini"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-15);
}
#[test]
fn cap_checked_and_finite_output() {
    let big = json!({"values": vec![1.0; 1_000_001]});
    assert!(handle_op("gini", &big).is_err());
    let r = handle_op("gini", &json!({"values":[1e308,1e308,0]})).unwrap();
    assert!(r["gini"].is_number());
}
