use ref_chelydrid::{handle_op, integrate_strike};
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    // Typo'd optional must not silently fall back to its default.
    assert!(handle_op(
        "integrate",
        &json!({"force_series":[1],"dt":0.1,"m_head":1,"drag_cdd":0})
    )
    .is_err());
    assert!(handle_op("pulse", &json!({"peak_force":1,"steps":3,"dt":0.1})).is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value":1,"cost_drag":0,"urgency_force":1,"step":3})
    )
    .is_err());
    assert!(handle_op("pulse", &json!([1, 2])).is_err());
}
#[test]
fn unknown_op_not_found() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn force_series_capped() {
    assert!(integrate_strike(&vec![0.0; 1_000_001], 0.1, 1.0, 0.0, 1.0, 1.0, 0.0).is_err());
}
#[test]
fn scaled_force_increment() {
    // f*dt/m = 1e308*1e-100/1e-100 = 1e308 finite; f/m alone overflows.
    let (v, x, peak) = integrate_strike(&[1e308], 1e-100, 1e-100, 0.0, 1.0, 1.0, 0.0).unwrap();
    assert!((v / 1e308 - 1.0).abs() < 1e-12, "{v}");
    assert!((x / 1e208 - 1.0).abs() < 1e-12, "{x}");
    assert_eq!(peak, v);
}
#[test]
fn scaled_drag_decrement() {
    // drag accel = cd*rho*area*v^2/(2m) = 1e308*1e308*1e-308 = 1e308 (m=0.5);
    // dt=5e-309 gives decrement 0.5 from v0=1. Direct product is inf.
    let (v, _x, peak) = integrate_strike(&[0.0], 5e-309, 0.5, 1e308, 1e308, 1e-308, 1.0).unwrap();
    assert!((v - 0.5).abs() < 1e-12, "{v}");
    assert_eq!(peak, 1.0);
}
#[test]
fn defaults_and_negative_zero_score() {
    // Absent optionals keep defaults; -0.0 work_value yields +0.0 score.
    let out = handle_op(
        "burst",
        &json!({"work_value":-0.0,"cost_drag":0.5,"urgency_force":100}),
    )
    .unwrap();
    let score = out["score"].as_f64().unwrap();
    assert_eq!(score, 0.0);
    assert!(score.is_sign_positive());
    assert!((out["distance"].as_f64().unwrap() - 0.3453624097610051).abs() < 1e-12);
    let neg = handle_op(
        "burst",
        &json!({"work_value":-2,"cost_drag":0.5,"urgency_force":100}),
    )
    .unwrap();
    assert!(neg["score"].as_f64().unwrap() < 0.0);
}
