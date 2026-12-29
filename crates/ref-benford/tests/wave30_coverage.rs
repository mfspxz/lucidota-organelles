//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_benford::{analyze, first_digit, handle_op};
use serde_json::json;

#[test]
fn first_digit_extreme_exponents_exact() {
    // repeated *10//10 scaling accumulates error: 1e-293 used to read 9
    assert_eq!(first_digit(1e-293).unwrap(), 1);
    assert_eq!(first_digit(1e-104).unwrap(), 1);
    assert_eq!(first_digit(1e293).unwrap(), 1);
    assert_eq!(first_digit(9e300).unwrap(), 9);
    assert_eq!(first_digit(5e-324).unwrap(), 5);
    assert_eq!(first_digit(-3e-250).unwrap(), 3);
    assert_eq!(first_digit(7e250).unwrap(), 7);
}

#[test]
fn analyze_exact_small() {
    let o = analyze(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0]).unwrap();
    assert_eq!(o["sample_size"], 10);
    assert_eq!(o["reliable"], false);
    assert_eq!(o["digits"][0]["count"], 2);
    assert_eq!(o["digits"][8]["count"], 1);
    assert!((o["chi_square"].as_f64().unwrap() - 2.3503346010548682).abs() < 1e-12);
    assert!((o["mad"].as_f64().unwrap() - 0.04490222029510274).abs() < 1e-12);
    assert_eq!(o["verdict"], "nonconformity");
}

#[test]
fn numbers_count_bounded() {
    assert!(analyze(&vec![1.0; 100_001]).is_err());
    assert!(analyze(&vec![1.0; 100_000]).is_ok());
    let big: Vec<f64> = vec![1.0; 100_001];
    assert!(handle_op("analyze", &json!({"numbers": big})).is_err());
}

#[test]
fn non_object_and_mistyped_rejected() {
    assert!(handle_op("analyze", &json!([1, 2])).is_err());
    assert!(handle_op("expected", &json!([1, 2])).is_err());
    assert!(handle_op("expected", &json!("x")).is_err());
    assert!(handle_op("analyze", &json!({"numbers": [1, true]})).is_err());
    assert!(handle_op("analyze", &json!({"numbers": [1, "2"]})).is_err());
    assert!(handle_op("analyze", &json!({"numbers": [1, null]})).is_err());
    assert!(handle_op("expected", &json!({})).is_ok());
}

#[test]
fn single_value_exact() {
    let o = analyze(&[1.0]).unwrap();
    assert!((o["chi_square"].as_f64().unwrap() - 2.321928094887362).abs() < 1e-12);
    assert!((o["mad"].as_f64().unwrap() - 0.1553266676302264).abs() < 1e-12);
    assert_eq!(o["digits"][0]["observed"], 1.0);
}

#[test]
fn sign_and_zero() {
    assert!(analyze(&[-0.0]).is_err());
    let o = analyze(&[1.0, -2.0]).unwrap();
    assert_eq!(o["digits"][0]["count"], 1);
    assert_eq!(o["digits"][1]["count"], 1);
    assert!(first_digit(0.0).is_err());
}
