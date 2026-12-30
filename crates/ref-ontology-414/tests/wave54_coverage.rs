use ref_ontology_414::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let out = handle_op("lookup", &json!({"symbol": "?1"})).unwrap();
    assert_eq!(out["index"], json!(137));
    let out = handle_op("symbols", &json!({"offset": 413, "limit": 1})).unwrap();
    assert_eq!(out["symbols"], json!(["THE_SPIRAL_IS_COMPLETE"]));
    let out = handle_op("lookup", &json!({"symbol": "NOT_A_SYMBOL"})).unwrap();
    assert_eq!(out["index"], json!(null));
    let out = handle_op("count", &json!({})).unwrap();
    assert_eq!(out["symbols"], json!(414));
}

#[test]
fn unknown_fields_rejected_all_ops() {
    assert!(handle_op("lookup", &json!({"symbol": "?1", "symbo1": "?2"})).is_err());
    assert!(handle_op(
        "block",
        &json!({"name": "Generator Loop (The Void)", "x": 1})
    )
    .is_err());
    assert!(handle_op("symbols", &json!({"offset": 0, "limti": 5})).is_err());
    assert!(handle_op("count", &json!({"verbose": true})).is_err());
}

#[test]
fn unknown_op_not_found_and_padded_identities_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("lookup", &json!({"symbol": " FACT_OBSERVED"})).is_err());
    assert!(handle_op("lookup", &json!({"symbol": "FACT_OBSERVED "})).is_err());
    assert!(handle_op("block", &json!({"name": " Generator Loop (The Void)"})).is_err());
    assert!(handle_op("block", &json!({"name": "Generator Loop (The Void) "})).is_err());
}

#[test]
fn non_object_inputs_rejected() {
    for bad in [json!("x"), json!([1]), json!(null), json!(7), json!(true)] {
        assert!(handle_op("symbols", &bad).is_err(), "{bad}");
        assert!(handle_op("count", &bad).is_err(), "{bad}");
        assert!(handle_op("lookup", &bad).is_err(), "{bad}");
        assert!(handle_op("block", &bad).is_err(), "{bad}");
    }
}

#[test]
fn unbounded_identity_strings_rejected() {
    let big = "A".repeat(4097);
    assert!(handle_op("lookup", &json!({"symbol": big})).is_err());
    let big = "B".repeat(4097);
    assert!(handle_op("block", &json!({"name": big})).is_err());
}

#[test]
fn symbols_limit_above_total_rejected_not_truncated() {
    assert!(handle_op("symbols", &json!({"limit": 415})).is_err());
    assert!(handle_op("symbols", &json!({"offset": 0, "limit": 100000})).is_err());
    // Boundary: limit == total is exact, offset beyond stays empty (pinned).
    let out = handle_op("symbols", &json!({"limit": 414})).unwrap();
    assert_eq!(out["symbols"].as_array().unwrap().len(), 414);
}
