use ref_percyphon_comms::handle_op;
use serde_json::json;
fn row(patch: serde_json::Value) -> serde_json::Value {
    let mut r = json!({"vuuid":"v1","name":"N","persona":"p","alias":null,
        "ternary_state":"candidate","relevance_confidence_bps":42,"seed":7,
        "authority":"auth","slots":[1,2]});
    r.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    r
}
#[test]
fn valid_semantics_preserved() {
    // Empty text/batch stay valid; row extra fields are passthrough-ignored
    // (output picks named fields); seed string form; substring matching.
    assert_eq!(
        handle_op("classify", &json!({"text":""})).unwrap()["pattern_class"],
        json!("none")
    );
    assert_eq!(
        handle_op("batch", &json!({"texts":[]})).unwrap(),
        json!({"results":[]})
    );
    let out = handle_op(
        "enrich",
        &json!({"row":row(json!({"extra":1,"seed":"s7"})),"text":"wireguard"}),
    )
    .unwrap();
    assert_eq!(out["slot_count"], json!(2));
    assert_eq!(out["comms_classification"]["pattern_class"], json!("vpn"));
}
#[test]
fn unknown_fields_and_op_status() {
    assert!(handle_op("classify", &json!({"text":"x","texxt":"y"})).is_err());
    assert!(handle_op("batch", &json!({"texts":["x"],"text":"y"})).is_err());
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({})),"text":"x","rows":{}})
    )
    .is_err());
    assert!(handle_op("classify", &json!("x")).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn padded_blank_identities() {
    for p in [
        json!({"vuuid":" v1"}),
        json!({"vuuid":" "}),
        json!({"name":"N "}),
        json!({"ternary_state":" candidate"}),
        json!({"authority":" "}),
        json!({"persona":" "}),
        json!({"persona":" p"}),
        json!({"alias":""}),
        json!({"seed":" "}),
        json!({"seed":" s7 "}),
    ] {
        assert!(
            handle_op("enrich", &json!({"row":row(p.clone()),"text":"x"})).is_err(),
            "{p}"
        );
    }
}
#[test]
fn bps_range_and_slots_cap() {
    // bps is basis points: >10000 is malformed, was passed through.
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({"relevance_confidence_bps":10001})),"text":"x"})
    )
    .is_err());
    let out = handle_op(
        "enrich",
        &json!({"row":row(json!({"relevance_confidence_bps":10000})),"text":"x"}),
    )
    .unwrap();
    assert_eq!(out["relevance_confidence_bps"], json!(10000));
    let slots: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({"slots":slots})),"text":"x"})
    )
    .is_err());
}
#[test]
fn text_and_batch_caps() {
    let big = "x".repeat(1_000_001);
    assert!(handle_op("classify", &json!({"text":big})).is_err());
    let texts: Vec<_> = (0..100_001).map(|_| json!("x")).collect();
    assert!(handle_op("batch", &json!({"texts":texts})).is_err());
    // Total batch work cap, not just count.
    let texts: Vec<_> = (0..11).map(|_| json!("x".repeat(100_000))).collect();
    assert!(handle_op("batch", &json!({"texts":texts})).is_err());
}
#[test]
fn enrich_text_cap() {
    let big = "x".repeat(1_000_001);
    assert!(handle_op("enrich", &json!({"row":row(json!({})),"text":big})).is_err());
    let ok = "x".repeat(1000);
    assert!(handle_op("enrich", &json!({"row":row(json!({})),"text":ok})).is_ok());
}
