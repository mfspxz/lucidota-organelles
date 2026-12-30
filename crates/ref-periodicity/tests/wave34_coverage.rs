use ref_periodicity::{detect, handle_op, histogram};
use serde_json::json;
#[test]
fn exact_valid_preserved() {
    let o = handle_op(
        "detect",
        &json!({"timestamps": [0, 60, 120, 180], "tolerance": 0.001}),
    )
    .unwrap();
    assert_eq!(o["period"], json!(60.0));
    assert_eq!(o["regularity"], json!(1.0));
    assert_eq!(o["periodic"], json!(true));
    assert_eq!(o["mean"], json!(60.0));
    let o = handle_op(
        "histogram",
        &json!({"values": [0.5, 1.5, 7.0], "bin_width": 2}),
    )
    .unwrap();
    assert_eq!(o["bins"][0]["count"], json!(2));
    assert_eq!(o["bins"][1]["lo"], json!(6.0));
}
#[test]
fn unknown_field_and_unknown_op() {
    for (op, bad) in [
        (
            "detect",
            json!({"timestamps": [0, 1, 2], "tolerance": 1, "bin_width": 2}),
        ),
        (
            "histogram",
            json!({"values": [1], "bin_width": 1, "tolerence": 1}),
        ),
        ("detect", json!([0, 1, 2])),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn huge_diffs_finite_stats() {
    // Mean/median overflowed to inf and std to NaN (JSON null).
    let o = detect(&[-1e308, 0.0, 1e308], 1.0).unwrap();
    assert_eq!(o["period"], json!(1e308));
    assert_eq!(o["mean"], json!(1e308));
    assert_eq!(o["median"], json!(1e308));
    assert_eq!(o["std"], json!(0.0));
    assert_eq!(o["periodic"], json!(true));
    let o = detect(&[0.0, 1e308, 1.5e308], 1.0).unwrap();
    assert_eq!(o["mean"], json!(7.5e307));
    assert_eq!(o["median"], json!(7.5e307));
    assert_eq!(o["std"], json!(2.5e307));
}
#[test]
fn histogram_overflow_rejected_not_panic() {
    // (v/width) overflowed, saturated to i64::MAX, then k+1 overflowed.
    assert!(histogram(&[1e308], 1e-308).is_err());
    assert!(histogram(&[-1e308], 1e-308).is_err());
    // hi edge overflowed to inf (JSON null).
    assert!(histogram(&[1e308], 1e308).is_err());
    assert!(handle_op(
        "histogram",
        &json!({"values": [1e308], "bin_width": 1e-308})
    )
    .is_err());
}
#[test]
fn direct_api_nonfinite_rejected_not_panic() {
    assert!(detect(&[0.0, f64::NAN, 2.0], 1.0).is_err());
    assert!(detect(&[0.0, 1.0, f64::INFINITY], 1.0).is_err());
    assert!(histogram(&[f64::NAN], 1.0).is_err());
    assert!(histogram(&[f64::INFINITY], 1.0).is_err());
}
#[test]
fn inputs_bounded() {
    let big: Vec<f64> = (0..1_000_001).map(|i| i as f64).collect();
    assert!(detect(&big, 1.0).is_err());
    assert!(histogram(&big, 1.0).is_err());
}
