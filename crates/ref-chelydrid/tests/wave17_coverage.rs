use ref_chelydrid::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn pulse_exact() {
    let out = handle_op("pulse", &json!({"peak_force": 10, "steps": 5})).unwrap();
    assert_eq!(out["force_series"], json!([0.0, 5.0, 10.0, 5.0, 0.0]));
    let one = handle_op("pulse", &json!({"peak_force": 7, "steps": 1})).unwrap();
    assert_eq!(one["force_series"], json!([7.0]));
}

#[test]
fn integrate_exact() {
    // No drag: v = 0.5, 1.0; x = 0.05 + 0.10 = 0.15.
    let out = handle_op(
        "integrate",
        &json!({"force_series": [10, 10], "dt": 0.1, "m_head": 2, "drag_cd": 0}),
    )
    .unwrap();
    approx(out["velocity"].as_f64().unwrap(), 1.0);
    approx(out["distance"].as_f64().unwrap(), 0.15);
    approx(out["peak_velocity"].as_f64().unwrap(), 1.0);
    // Default drag (cd 0.3, rho 1000, area 0.001): second step loses
    // 0.3*1000*0.001*0.25/(2*2)*0.1 = 0.001875 of velocity.
    let drag = handle_op(
        "integrate",
        &json!({"force_series": [10, 10], "dt": 0.1, "m_head": 2}),
    )
    .unwrap();
    approx(drag["velocity"].as_f64().unwrap(), 0.998125);
    approx(drag["distance"].as_f64().unwrap(), 0.1498125);
    approx(drag["peak_velocity"].as_f64().unwrap(), 0.998125);
}

#[test]
fn burst_exact() {
    // pulse(100, 12) integrated at dt 0.01, m 1, cd 0.5, rho=area=1:
    // distance 0.3453624097610051, score = work_value * distance.
    let out = handle_op(
        "burst",
        &json!({"work_value": 2, "cost_drag": 0.5, "urgency_force": 100}),
    )
    .unwrap();
    approx(out["distance"].as_f64().unwrap(), 0.3453624097610051);
    approx(out["score"].as_f64().unwrap(), 0.6907248195220102);
}

#[test]
fn malformed_v0_and_params_rejected() {
    assert!(handle_op(
        "integrate",
        &json!({"force_series": [], "dt": 0.1, "m_head": 1, "v0": -1})
    )
    .is_err());
    assert!(handle_op(
        "integrate",
        &json!({"force_series": [1], "dt": 0, "m_head": 1})
    )
    .is_err());
    assert!(handle_op(
        "integrate",
        &json!({"force_series": [1], "dt": 0.1, "m_head": -1})
    )
    .is_err());
    assert!(handle_op(
        "integrate",
        &json!({"force_series": [1], "dt": 0.1, "m_head": 1, "drag_cd": -0.1})
    )
    .is_err());
}

#[test]
fn malformed_steps_and_clamps_rejected() {
    assert!(handle_op("pulse", &json!({"peak_force": 1, "steps": 2_000_000})).is_err());
    assert!(handle_op("pulse", &json!({"peak_force": -1, "steps": 5})).is_err());
    // Burst must not silently default/clamp mistyped or negative
    // inputs.
    assert!(handle_op(
        "burst",
        &json!({"work_value": 1, "cost_drag": 0.5, "urgency_force": 10, "steps": "12"})
    )
    .is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value": 1, "cost_drag": 0.5, "urgency_force": -10})
    )
    .is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value": 1, "cost_drag": -0.5, "urgency_force": 10})
    )
    .is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value": 1, "cost_drag": 0.5, "urgency_force": 10, "steps": 2_000_000})
    )
    .is_err());
}

#[test]
fn overflow_rejected() {
    assert!(handle_op(
        "integrate",
        &json!({"force_series": [1e308], "dt": 10, "m_head": 1, "drag_cd": 0})
    )
    .is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value": 1e308, "cost_drag": 0, "urgency_force": 1e308})
    )
    .is_err());
}
