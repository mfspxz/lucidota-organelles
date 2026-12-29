use ref_pheromone::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn clamp_limit_exact() {
    for (limit, want) in [
        (-5, 1),
        (0, 1),
        (1, 1),
        (20, 20),
        (1000, 1000),
        (5000, 1000),
    ] {
        let out = handle_op("clamp_limit", &json!({"limit": limit})).unwrap();
        assert_eq!(out["limit"], json!(want), "{limit}");
    }
}

#[test]
fn decay_exact() {
    // signal 8, half-life 1h, age 2h -> 2.0; age 0 -> 8.0;
    // half-life 0.5h (1800s), age 1h -> 8 * 0.5^2 = 2.0 (no 1h floor);
    // half-life 2h, age 1h -> 8 / sqrt(2).
    let out = handle_op(
        "decay",
        &json!({"rows": [
            {"signal_value": 8, "half_life_seconds": 3600, "age_hours": 2},
            {"signal_value": 8, "half_life_seconds": 3600, "age_hours": 0},
            {"signal_value": 8, "half_life_seconds": 1800, "age_hours": 1},
            {"signal_value": 8, "half_life_seconds": 7200, "age_hours": 1}]}),
    )
    .unwrap();
    approx(out["rows"][0]["decayed_value"].as_f64().unwrap(), 2.0);
    approx(out["rows"][1]["decayed_value"].as_f64().unwrap(), 8.0);
    approx(out["rows"][2]["decayed_value"].as_f64().unwrap(), 2.0);
    approx(
        out["rows"][3]["decayed_value"].as_f64().unwrap(),
        5.656854249492381,
    );
    assert_eq!(out["rows_seen"], json!(4));
    assert_eq!(out["rows_updated"], json!(4));
    assert_eq!(out["status"], json!("PASS"));
    assert_eq!(out["graph_writes_performed"], json!(false));
}

#[test]
fn decay_limit_and_passthrough_exact() {
    let out = handle_op(
        "decay",
        &json!({"limit": 1, "rows": [
            {"id": "a", "signal_value": 5, "half_life_seconds": 3600, "age_hours": 3},
            {"id": "b", "signal_value": 5, "half_life_seconds": 3600, "age_hours": 0}]}),
    )
    .unwrap();
    assert_eq!(out["rows_seen"], json!(1));
    assert_eq!(out["rows"][0]["id"], json!("a"));
    approx(out["rows"][0]["decayed_value"].as_f64().unwrap(), 0.625);
    let empty = handle_op("decay", &json!({"rows": []})).unwrap();
    assert_eq!(empty["rows_seen"], json!(0));
    assert_eq!(empty["rows"], json!([]));
}

#[test]
fn signal_report_exact() {
    let out = handle_op("signal_report", &json!({"surface_key": "s1"})).unwrap();
    assert_eq!(out["action"], json!("signal"));
    assert_eq!(out["execute_performed"], json!(false));
    assert_eq!(out["db_writes_performed"], json!(false));
    assert_eq!(out["graph_writes_performed"], json!(false));
    assert_eq!(out["signal_kind"], json!("used"));
    approx(out["signal_value"].as_f64().unwrap(), 1.0);
    assert_eq!(out["pheromone_uuid"], json!(null));
    assert_eq!(out["status"], json!("PASS"));
    let full = handle_op(
        "signal_report",
        &json!({"surface_key": "s1", "execute": true, "signal_kind": "seen",
                "signal_value": 2.5, "pheromone_uuid": "u-1"}),
    )
    .unwrap();
    assert_eq!(full["execute_performed"], json!(true));
    assert_eq!(full["signal_kind"], json!("seen"));
    approx(full["signal_value"].as_f64().unwrap(), 2.5);
    assert_eq!(full["pheromone_uuid"], json!("u-1"));
}

#[test]
fn decay_malformed_rejected() {
    for bad in [
        json!({"rows": [], "limit": "2"}),
        json!({"rows": [], "limit": 1.5}),
        json!({"rows": [], "limit": true}),
        json!({"rows": {}}),
        json!({}),
        json!({"rows": [7]}),
        json!({"rows": [{"signal_value": 1, "half_life_seconds": 3600, "age_hours": -1}]}),
        json!({"rows": [{"signal_value": 1, "half_life_seconds": 0, "age_hours": 0}]}),
        json!({"rows": [{"signal_value": 1, "half_life_seconds": -3600, "age_hours": 0}]}),
        json!({"rows": [{"signal_value": -1, "half_life_seconds": 3600, "age_hours": 0}]}),
        json!({"rows": [{"half_life_seconds": 3600, "age_hours": 0}]}),
        json!({"rows": [{"signal_value": "1", "half_life_seconds": 3600, "age_hours": 0}]}),
    ] {
        assert!(handle_op("decay", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("clamp_limit", &json!({"limit": 1.5})).is_err());
    assert!(handle_op("clamp_limit", &json!({})).is_err());
}

#[test]
fn signal_report_malformed_rejected() {
    for bad in [
        json!({"surface_key": ""}),
        json!({"surface_key": 7}),
        json!({}),
        json!({"surface_key": "s", "execute": "yes"}),
        json!({"surface_key": "s", "signal_kind": 7}),
        json!({"surface_key": "s", "signal_kind": ""}),
        json!({"surface_key": "s", "signal_value": "1"}),
        json!({"surface_key": "s", "signal_value": -1}),
        json!({"surface_key": "s", "pheromone_uuid": 42}),
        json!({"surface_key": "s", "pheromone_uuid": ""}),
    ] {
        assert!(handle_op("signal_report", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
