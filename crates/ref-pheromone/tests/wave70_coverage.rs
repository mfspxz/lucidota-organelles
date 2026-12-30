//! Wave70: closed schemas, exact-integer bound, identity bounds, row payload cap.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_pheromone::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":1,"half_life_seconds":3600,"signal_value":4,"note":"keep"}]}),
    )
    .unwrap();
    assert_eq!(out["rows"][0]["decayed_value"], json!(2.0));
    assert_eq!(out["rows"][0]["note"], json!("keep"));
    let s = handle_op("signal_report", &json!({"surface_key":"s1","signal_kind":"seen","signal_value":2,"pheromone_uuid":"u-1","execute":true})).unwrap();
    assert_eq!(s["signal_value"], json!(2.0));
    assert_eq!(s["execute_performed"], json!(true));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[1].input_schema["properties"]
        .get("limit")
        .is_some());
    assert_eq!(
        m.contracts[1].input_schema["properties"]["rows"]["maxItems"],
        100000
    );
    for f in ["execute", "signal_kind", "signal_value", "pheromone_uuid"] {
        assert!(
            m.contracts[2].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn exact_integer_bound_not_rounded() {
    let big = 9007199254740993u64; // 2^53+1, rounds through f64
    assert!(handle_op(
        "signal_report",
        &json!({"surface_key":"s","signal_value":big})
    )
    .is_err());
    assert!(handle_op(
        "decay",
        &json!({"rows":[{"age_hours":big,"half_life_seconds":3600,"signal_value":1}]})
    )
    .is_err());
    assert!(handle_op(
        "decay",
        &json!({"rows":[{"age_hours":0,"half_life_seconds":3600,"signal_value":big}]})
    )
    .is_err());
}
#[test]
fn identity_fields_bounded_unpadded() {
    for bad in [
        json!({"surface_key":" s1"}),
        json!({"surface_key":"s1","signal_kind":" seen"}),
        json!({"surface_key":"s1","pheromone_uuid":" u-1"}),
        json!({"surface_key":"x".repeat(4097)}),
        json!({"surface_key":"s1","signal_kind":"x".repeat(4097)}),
        json!({"surface_key":"s1","pheromone_uuid":"x".repeat(4097)}),
    ] {
        assert!(handle_op("signal_report", &bad).is_err(), "{bad}");
    }
}
#[test]
fn decay_row_payload_bounded() {
    let big = "x".repeat(5000);
    assert!(handle_op(
        "decay",
        &json!({"rows":[{"age_hours":0,"half_life_seconds":3600,"signal_value":1,"note":big}]})
    )
    .is_err());
}
#[test]
fn guard_clamp_defaults_and_negative_zero() {
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit":-5})).unwrap()["limit"],
        json!(1)
    );
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit":5000})).unwrap()["limit"],
        json!(1000)
    );
    let s = handle_op(
        "signal_report",
        &json!({"surface_key":"s1","signal_value":-0.0}),
    )
    .unwrap();
    assert_eq!(s["signal_kind"], json!("used"));
    assert_eq!(s["pheromone_uuid"], json!(null));
    assert!(s["signal_value"].as_f64().unwrap().is_sign_positive());
    let e = handle_op("decay", &json!({"rows":[]})).unwrap();
    assert_eq!(e["rows_seen"], json!(0));
}
