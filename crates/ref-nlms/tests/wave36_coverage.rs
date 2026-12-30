use ref_nlms::{handle_op, update};
use serde_json::{json, Value};
#[test]
fn unknown_fields_rejected() {
    // predict takes no mu/eps; typo'd mu must not silently default.
    assert!(handle_op("predict", &json!({"weights":[1],"x":[2],"mu":99})).is_err());
    assert!(handle_op(
        "update",
        &json!({"weights":[1],"x":[2],"target":3,"muu":0.5})
    )
    .is_err());
    assert!(handle_op("train", &json!({"weights":[1],"samples":[[[2],3]],"x":[2]})).is_err());
    assert!(handle_op("predict", &json!([1])).is_err());
}
#[test]
fn unknown_op_not_found_even_without_weights() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn dimensions_and_samples_capped() {
    assert!(update(&vec![0.0; 1_000_001], &vec![0.0; 1_000_001], 1.0, 0.5, 1e-9).is_err());
    let samples: Vec<Value> = (0..100_001).map(|_| json!([[0], 0])).collect();
    assert!(handle_op("train", &json!({"weights":[0],"samples":samples})).is_err());
}
#[test]
fn scaled_predict_cancellation() {
    // Terms are +inf/-inf directly; true dot is exactly 0.
    let out = handle_op("predict", &json!({"weights":[1e308,1e308],"x":[10,-10]})).unwrap();
    assert_eq!(out["prediction"].as_f64().unwrap(), 0.0);
    assert!(out["prediction"].as_f64().unwrap().is_sign_positive());
    // Note: 1e308 + 1 - 1e308 small-term cancellation precision is
    // residual UNKNOWN (f64 dot semantics), not asserted here.
}
#[test]
fn scaled_update_power_overflow() {
    // power = (1e200)^2 overflows; term = mu*error*x/power = 1 exactly-ish.
    let out = handle_op(
        "update",
        &json!({"weights":[0],"x":[1e200],"target":1e200,"mu":1}),
    )
    .unwrap();
    assert!((out["weights"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert_eq!(out["error"].as_f64().unwrap(), 1e200);
}
#[test]
fn scaled_update_prediction_overflow_error_finite() {
    // pred = 9e307*2 = 1.8e308 (overflows), error = 1.7e308-1.8e308 = -1e307,
    // term = 1 * -1e307 * 2 / 4 = -5e306, w = 9e307-5e306 = 8.5e307.
    let out = handle_op(
        "update",
        &json!({"weights":[9e307],"x":[2],"target":1.7e308,"mu":1,"eps":0.0}),
    )
    .unwrap_err();
    let _ = out; // eps=0 stays rejected (preserved); valid eps below
    let out = handle_op(
        "update",
        &json!({"weights":[9e307],"x":[2],"target":1.7e308,"mu":1,"eps":1e-300}),
    )
    .unwrap();
    assert!(
        (out["error"].as_f64().unwrap() / -1e307 - 1.0).abs() < 1e-12,
        "{}",
        out["error"]
    );
    assert!(
        (out["weights"][0].as_f64().unwrap() / 8.5e307 - 1.0).abs() < 1e-12,
        "{}",
        out["weights"][0]
    );
}
