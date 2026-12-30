//! Wave69: closed schemas, exact values, optional order, cap-before-clone.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_chelydrid::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let p = handle_op("pulse", &json!({"peak_force":10,"steps":5})).unwrap();
    assert_eq!(p["force_series"], json!([0.0, 5.0, 10.0, 5.0, 0.0]));
    let i = handle_op(
        "integrate",
        &json!({"force_series":[1,1],"dt":0.1,"m_head":1,"drag_cd":0}),
    )
    .unwrap();
    assert!((i["velocity"].as_f64().unwrap() - 0.2).abs() < 1e-12);
    let b = handle_op(
        "burst",
        &json!({"work_value":2,"cost_drag":0.5,"urgency_force":100}),
    )
    .unwrap();
    assert!(b["score"].as_f64().unwrap() > 0.0);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in [
        "force_series",
        "dt",
        "m_head",
        "drag_cd",
        "fluid_density",
        "area",
        "v0",
    ] {
        assert!(m.contracts[0].input_schema["properties"].get(f).is_some());
    }
    assert_eq!(
        m.contracts[0].input_schema["properties"]["force_series"]["maxItems"],
        1000000
    );
    for f in ["work_value", "cost_drag", "urgency_force", "steps"] {
        assert!(m.contracts[2].input_schema["properties"].get(f).is_some());
    }
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "integrate",
        &json!({"force_series":[big],"dt":0.1,"m_head":1})
    )
    .is_err());
    assert!(handle_op("integrate", &json!({"force_series":[],"dt":big,"m_head":1})).is_err());
    assert!(handle_op("pulse", &json!({"peak_force":big,"steps":3})).is_err());
    assert!(handle_op(
        "burst",
        &json!({"work_value":big,"cost_drag":0.5,"urgency_force":1})
    )
    .is_err());
}
#[test]
fn mistyped_optionals_not_masked_by_required() {
    let e = handle_op("integrate", &json!({"drag_cd":"x"})).unwrap_err();
    assert!(e.message.contains("drag_cd"), "{}", e.message);
    let e = handle_op("integrate", &json!({"v0":"x"})).unwrap_err();
    assert!(e.message.contains("v0"), "{}", e.message);
    let e = handle_op("burst", &json!({"work_value":"x"})).unwrap_err();
    assert!(e.message.contains("work_value"), "{}", e.message);
}
#[test]
fn force_cap_checked_before_conversion() {
    // Over-cap series must hit the cap, not element conversion/cloning.
    let series: Vec<_> = (0..1_000_001).map(|_| json!("x")).collect();
    let e = handle_op(
        "integrate",
        &json!({"force_series":series,"dt":0.1,"m_head":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_defaults_and_negative_zero() {
    // Absent drag/fluid/area/v0 and burst steps keep defaults; -0.0
    // work_value yields +0.0 score.
    let i = handle_op("integrate", &json!({"force_series":[],"dt":0.1,"m_head":1})).unwrap();
    assert_eq!(i["velocity"], json!(0.0));
    let b = handle_op(
        "burst",
        &json!({"work_value":-0.0,"cost_drag":0.5,"urgency_force":100}),
    )
    .unwrap();
    assert_eq!(b["score"].as_f64().unwrap().to_bits(), 0.0f64.to_bits());
    assert!((b["distance"].as_f64().unwrap() - 0.3453624097610051).abs() < 1e-12);
}
