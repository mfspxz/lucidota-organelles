//! Wave68: closed schemas, exact times, padded key identities,
//! key-value length cap.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_temporal_motifs::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "sessionize",
        &json!({"events":[{"t":0,"type":"a","extra":1},{"t":1801,"type":"b"}]}),
    )
    .unwrap();
    assert_eq!(out["sizes"], json!([1, 1]));
    assert_eq!(out["sessions"][0][0]["extra"], 1);
    let b = handle_op(
        "bursts",
        &json!({"events":[{"type":"a"},{"type":"a"},{"type":"b"}]}),
    )
    .unwrap();
    assert_eq!(b["bursts"][0]["key"], "a");
    let m = handle_op(
        "motifs",
        &json!({"sessions":[[{"type":"a"},{"type":"b"}],[{"type":"a"},{"type":"b"}]]}),
    )
    .unwrap();
    assert_eq!(m["motifs"][0]["support"], 2);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let s = &manifest().contracts[0].input_schema;
    assert_eq!(s["properties"]["events"]["maxItems"], 100000);
    assert!(s["properties"].get("gap_seconds").is_some());
    assert!(manifest().contracts[1].input_schema["properties"]
        .get("key")
        .is_some());
    assert!(manifest().contracts[2].input_schema["properties"]
        .get("min_support")
        .is_some());
}
#[test]
fn times_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("sessionize", &json!({"events":[{"t":big}]})).is_err());
    assert!(handle_op("sessionize", &json!({"events":[],"gap_seconds":big})).is_err());
}
#[test]
fn padded_key_identity_rejected() {
    assert!(handle_op("bursts", &json!({"events":[{"type":" a"},{"type":"a"}]})).is_err());
    assert!(handle_op("motifs", &json!({"sessions":[[{"type":"a "}]]})).is_err());
    assert!(handle_op("bursts", &json!({"key":" type","events":[{" type":"a"}]})).is_err());
}
#[test]
fn oversized_key_value_rejected() {
    let big = "k".repeat(4097);
    assert!(handle_op("bursts", &json!({"events":[{"type":big}]})).is_err());
}
#[test]
fn guard_defaults_and_empty_preserved() {
    assert_eq!(
        handle_op("sessionize", &json!({"events":[]})).unwrap()["n_sessions"],
        0
    );
    assert_eq!(
        handle_op("bursts", &json!({"events":[]})).unwrap()["bursts"],
        json!([])
    );
    let m = handle_op("motifs", &json!({"sessions":[[{"type":"a"}]]})).unwrap();
    assert_eq!(m["motifs"], json!([]));
    let at_cap = "k".repeat(4096);
    assert!(handle_op("bursts", &json!({"events":[{"type":at_cap}]})).is_ok());
}
