use ref_percyphon::handle_op;
use serde_json::json;
#[test]
fn valid_defaults_preserved() {
    let v = handle_op("expansion", &json!({"seed":"s"})).unwrap();
    assert_eq!(v["expansion"].as_array().unwrap().len(), 8);
    let v = handle_op("scaffold", &json!({"villagers":[],"fluid_slots":0})).unwrap();
    assert_eq!(v["seed"], "lucidota-villager-baseline");
    let v = handle_op("matrix_summary", &json!({"villagers":[" x "]})).unwrap();
    assert_eq!(v["source"], "Runtime");
    // Pre-existing truncation: >5000 villagers, source_count capped 5000.
    let villagers: Vec<String> = (0..5001).map(|i| format!("v{i}")).collect();
    let v = handle_op("scaffold", &json!({"villagers":villagers,"fluid_slots":0})).unwrap();
    assert_eq!(v["source_count"], 5000);
}
#[test]
fn unknown_fields_typos_nonobject_and_unknown_op() {
    assert!(handle_op("relevance", &json!({"seed":"a","bogus":1})).is_err());
    assert!(handle_op("scaffold", &json!({"villagers":["a"],"fluid_slot":2})).is_err());
    assert!(handle_op("relevance", &json!(["a"])).is_err(), "non-object");
    assert_eq!(
        handle_op("relevancee", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn mistyped_optionals_not_silently_defaulted() {
    for bad in [json!("2"), json!(2.5), json!(-1)] {
        assert!(handle_op("scaffold", &json!({"villagers":["a"],"fluid_slots":bad})).is_err());
    }
    for bad in [json!("2"), json!(-1), json!(1.5)] {
        assert!(handle_op("curator", &json!({"seeds":["a"],"top_k":bad})).is_err());
        assert!(handle_op("expansion", &json!({"seed":"a","n":bad})).is_err());
    }
    // Mistyped source silently became "Runtime".
    assert!(handle_op("matrix_summary", &json!({"villagers":["x"],"source":123})).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    assert!(handle_op(
        "scaffold",
        &json!({"villagers":["a"],"fluid_slots":100_001})
    )
    .is_err());
    assert!(handle_op("expansion", &json!({"seed":"a","n":100_001})).is_err());
    let seeds: Vec<String> = (0..100_001).map(|i| format!("s{i}")).collect();
    assert!(handle_op("curator", &json!({"seeds":seeds})).is_err());
    let villagers: Vec<String> = (0..100_001).map(|i| format!("v{i}")).collect();
    assert!(handle_op("scaffold", &json!({"villagers":villagers,"fluid_slots":0})).is_err());
    assert!(handle_op("relevance", &json!({"seed":"a".repeat(1_000_001)})).is_err());
}
#[test]
fn blank_and_padded_identities_rejected() {
    assert!(handle_op("relevance", &json!({"seed":""})).is_err());
    assert!(handle_op("relevance", &json!({"seed":" alpha"})).is_err());
    assert!(handle_op("expansion", &json!({"seed":" "})).is_err());
    assert!(handle_op("curator", &json!({"seeds":["alpha"," alpha"]})).is_err());
    assert!(handle_op("curator", &json!({"seeds":[""]})).is_err());
    assert!(handle_op("scaffold", &json!({"villagers":[""],"fluid_slots":0})).is_err());
    assert!(handle_op("scaffold", &json!({"villagers":[" a"],"fluid_slots":0})).is_err());
    assert!(handle_op(
        "matrix_summary",
        &json!({"villagers":["x"],"source":" Runtime"})
    )
    .is_err());
    assert!(handle_op("matrix_summary", &json!({"villagers":["x"],"source":""})).is_err());
}
#[test]
fn seed_amplification_capped() {
    // One 1000-char term repeated to 5000 columns = ~5M-char seed.
    assert!(handle_op("matrix_summary", &json!({"villagers":["x".repeat(1000)]})).is_err());
    let villagers: Vec<String> = (0..5000).map(|_| "x".repeat(1000)).collect();
    assert!(handle_op("scaffold", &json!({"villagers":villagers,"fluid_slots":0})).is_err());
}
