use ref_bayes::{bayes_update, handle_op};
use serde_json::json;
#[test]
fn exact_values() {
    let o = handle_op(
        "posterior",
        &json!({"prior":0.2,"likelihood":0.9,"false_positive":0.1}),
    )
    .unwrap();
    assert!((o["marginal"].as_f64().unwrap() - 0.26).abs() < 1e-15);
    assert!((o["posterior"].as_f64().unwrap() - 0.18 / 0.26).abs() < 1e-15);
}
#[test]
fn update_underflow_not_zero() {
    // prior*likelihood underflows f64; posterior is exactly 1e-200.
    let o = handle_op(
        "update",
        &json!({"prior":1e-200,"likelihood":1e-200,"marginal":1e-200}),
    )
    .unwrap();
    let p = o["posterior"].as_f64().unwrap();
    assert!(p > 0.0 && (p / 1e-200 - 1.0).abs() < 1e-12, "{p}");
    assert_eq!(bayes_update(5e-324, 1.0, 5e-324).unwrap(), 1.0);
}
#[test]
fn posterior_composition_underflow_not_zero() {
    let o = handle_op(
        "posterior",
        &json!({"prior":1e-200,"likelihood":1e-200,"false_positive":1e-200}),
    )
    .unwrap();
    let p = o["posterior"].as_f64().unwrap();
    assert!(p > 0.0 && (p / 1e-200 - 1.0).abs() < 1e-9, "{p} {}", o);
}
#[test]
fn boundary_rounding_not_inconsistent() {
    // 0.1*0.1/0.01 = 1 mathematically; f64 gives 1.0000000000000002.
    let o = handle_op(
        "update",
        &json!({"prior":0.1,"likelihood":0.1,"marginal":0.01}),
    )
    .unwrap();
    assert_eq!(o["posterior"].as_f64().unwrap(), 1.0);
    // Same boundary under divide-first ordering: (0.07/0.0049)*0.07 > 1 by 1 ulp.
    let o = handle_op(
        "update",
        &json!({"prior": 0.07, "likelihood": 0.07, "marginal": 0.0049}),
    )
    .unwrap();
    assert_eq!(o["posterior"].as_f64().unwrap(), 1.0);
    assert!(handle_op(
        "update",
        &json!({"prior":0.5,"likelihood":0.5,"marginal":0.1})
    )
    .is_err());
}
#[test]
fn unknown_field_and_non_object_rejected() {
    assert!(handle_op(
        "marginal",
        &json!({"prior":0.5,"likelihood":0.5,"false_positive":0.5,"priorr":0.1})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"prior":0.5,"likelihood":0.5,"marginal":0.5,"false_positive":0.5})
    )
    .is_err());
    for bad in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("marginal", &bad).is_err());
    }
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn negative_zero_normalized_and_nan_rejected() {
    let o = handle_op(
        "update",
        &json!({"prior":-0.0,"likelihood":0.5,"marginal":0.5}),
    )
    .unwrap();
    assert_eq!(o["posterior"].as_f64().unwrap().signum(), 1.0);
    assert!(bayes_update(f64::NAN, 0.5, 0.5).is_err());
    assert!(bayes_update(0.5, 0.5, f64::INFINITY).is_err());
}
