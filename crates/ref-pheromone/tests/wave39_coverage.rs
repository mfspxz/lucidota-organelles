use ref_pheromone::handle_op;
use serde_json::json;

#[test]
fn decay_and_clamp_exact() {
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit": -5})).unwrap()["limit"],
        json!(1)
    );
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit": 5000})).unwrap()["limit"],
        json!(1000)
    );
    let out = handle_op(
        "decay",
        &json!({"rows": [
            {"age_hours": 2.0, "half_life_seconds": 3600.0, "signal_value": 8.0, "note": "keep"}
        ]}),
    )
    .unwrap();
    assert_eq!(out["rows"][0]["decayed_value"], json!(2.0));
    assert_eq!(out["rows"][0]["note"], json!("keep"));
    assert_eq!(out["rows_seen"], json!(1));
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("clamp_limit", &json!({"limit": 5, "limt": 6})).is_err());
    assert!(handle_op("decay", &json!({"rows": [], "limt": 6})).is_err());
    assert!(handle_op(
        "signal_report",
        &json!({"surface_key": "k", "signal_valu": 2.0})
    )
    .is_err());
    assert!(handle_op("decay", &json!([])).is_err());
}

#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("decai", &json!({})).unwrap_err().code,
        "not_found"
    );
}

#[test]
fn whitespace_keys_rejected() {
    assert!(handle_op("signal_report", &json!({"surface_key": "  "})).is_err());
    assert!(handle_op(
        "signal_report",
        &json!({"surface_key": "k", "signal_kind": " "})
    )
    .is_err());
    assert!(handle_op(
        "signal_report",
        &json!({"surface_key": "k", "pheromone_uuid": " "})
    )
    .is_err());
}

#[test]
fn rows_input_capped() {
    let rows: Vec<_> = (0..100_001)
        .map(|_| json!({"age_hours": 0.0, "half_life_seconds": 3600.0, "signal_value": 1.0}))
        .collect();
    assert!(handle_op("decay", &json!({"rows": rows})).is_err());
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op(
        "signal_report",
        &json!({"surface_key": "k", "signal_value": -0.0}),
    )
    .unwrap();
    assert_eq!(
        out["signal_value"].as_f64().unwrap().to_bits(),
        0.0f64.to_bits()
    );
    let out = handle_op(
        "decay",
        &json!({"rows": [
            {"age_hours": 0.0, "half_life_seconds": 3600.0, "signal_value": -0.0}
        ]}),
    )
    .unwrap();
    assert_eq!(
        out["rows"][0]["decayed_value"].as_f64().unwrap().to_bits(),
        0.0f64.to_bits()
    );
}
