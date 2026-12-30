use ref_honeybee::handle_op;
use serde_json::json;
#[test]
fn exact_values_and_defaults() {
    let o = handle_op("update", &json!({"store":5,"inflow":[1,2],"outflow":[1]})).unwrap();
    assert_eq!(o["delta"].as_f64().unwrap(), 2.0);
    assert_eq!(o["store"].as_f64().unwrap(), 7.0);
    assert_eq!(o["dance_duration"].as_f64().unwrap(), 3.0);
}
#[test]
fn flow_cancellation_not_nan_rejected() {
    // Sums are each +inf directly; true delta is 0.
    let o = handle_op(
        "update",
        &json!({"store":5,"inflow":[1e308,1e308],"outflow":[1e308,1e308]}),
    )
    .unwrap();
    assert_eq!(o["delta"].as_f64().unwrap(), 0.0);
    assert_eq!(o["store"].as_f64().unwrap(), 5.0);
}
#[test]
fn genuine_overflow_still_rejected() {
    assert!(handle_op(
        "update",
        &json!({"store":5,"inflow":[1e308,1e308],"outflow":[]})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"store":1e308,"inflow":[1e308],"outflow":[],"dt":1e308})
    )
    .is_err());
}
#[test]
fn rate_overflow_cancellation_exact() {
    // alpha*4 and beta*2 both overflow to +inf; true delta = 0.
    let o = handle_op(
        "update",
        &json!({"store":5,"inflow":[4],"outflow":[2],"alpha":5e307,"beta":1e308}),
    )
    .unwrap();
    assert_eq!(o["delta"].as_f64().unwrap(), 0.0, "{}", o);
    assert_eq!(o["store"].as_f64().unwrap(), 5.0);
}
#[test]
fn flows_bounded_and_unknown_field_rejected() {
    let many = vec![0.0; 1_000_001];
    assert!(handle_op("update", &json!({"store":1,"inflow":many,"outflow":[]})).is_err());
    assert!(handle_op(
        "update",
        &json!({"store":1,"inflow":[],"outflow":[],"alphaa":2})
    )
    .is_err());
    assert!(handle_op("dance", &json!({"delta_store":1,"store":1})).is_err());
}
#[test]
fn unknown_op_not_found_non_object_and_negative_zero() {
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
    for bad in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("update", &bad).is_err());
    }
    let o = handle_op("update", &json!({"store":1,"inflow":[-0.0],"outflow":[]})).unwrap();
    assert_eq!(o["delta"].as_f64().unwrap().signum(), 1.0);
}
