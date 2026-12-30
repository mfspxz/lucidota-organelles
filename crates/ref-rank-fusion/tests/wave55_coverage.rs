use ref_rank_fusion::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // duplicate across lists is the point of RRF; absent k defaults 60
    let out = handle_op("rrf", &json!({"lists":[["x","y"],["y","z"]]})).unwrap();
    assert_eq!(out["fused"][0]["id"], json!("y"));
    assert_eq!(
        handle_op("rrf", &json!({"lists":[]})).unwrap()["fused"],
        json!([])
    );
    assert!(handle_op("rrf", &json!({"lists":[["a","b"]],"k":0})).is_ok());
    let d = handle_op(
        "dedup",
        &json!({"ranking":["a1","a2","b1"],"groups":{"a1":"a","a2":"a"}}),
    )
    .unwrap();
    assert_eq!(d["ranking"], json!(["a1", "b1"]));
    // ranking duplicate with no group collapses (pre-existing)
    let d = handle_op("dedup", &json!({"ranking":["a","b","a"],"groups":{}})).unwrap();
    assert_eq!(d["ranking"], json!(["a", "b"]));
}
#[test]
fn unknown_and_cross_fields_rejected() {
    for (op, bad) in [
        ("rrf", json!({"lists":[["a"]],"k":60,"weight":2})),
        ("rrf", json!({"lists":[["a"]],"groups":{}})),
        ("rrf", json!({"lists":[["a"]],"K":60})),
        ("dedup", json!({"ranking":["a"],"groups":{},"k":60})),
        (
            "dedup",
            json!({"ranking":["a"],"groups":{},"lists":[["a"]]}),
        ),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn empty_and_padded_ids_rejected() {
    for bad in [
        json!({"lists":[[""]]}),
        json!({"lists":[[" a","a"]]}),
        json!({"lists":[["a "]]}),
        json!({"lists":[["a"," b"]]}),
    ] {
        assert!(handle_op("rrf", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("dedup", &json!({"ranking":[""],"groups":{}})).is_err());
    assert!(handle_op("dedup", &json!({"ranking":[" a"],"groups":{}})).is_err());
}
#[test]
fn duplicate_id_within_one_list_rejected() {
    // same list ranking an id twice double-counts its RRF score
    assert!(handle_op("rrf", &json!({"lists":[["a","b","a"]]})).is_err());
    assert!(handle_op("rrf", &json!({"lists":[["a"],["b","b"]]})).is_err());
}
#[test]
fn group_identity_defects_rejected() {
    for bad in [
        json!({"ranking":["a1","a2"],"groups":{" a1":"a","a2":"a"}}),
        json!({"ranking":["a1"],"groups":{"":"a"}}),
        json!({"ranking":["a1","b1"],"groups":{"a1":"","b1":""}}),
        json!({"ranking":["a1","b1"],"groups":{"a1":" a","b1":"a"}}),
        json!({"ranking":["a1"],"groups":{"a1":"a "}}),
    ] {
        assert!(handle_op("dedup", &bad).is_err(), "{bad}");
    }
    // group key longer than id cap
    let long = "x".repeat(4097);
    let mut groups = serde_json::Map::new();
    groups.insert(long, json!("a"));
    assert!(handle_op("dedup", &json!({"ranking":["a"],"groups":groups})).is_err());
}
#[test]
fn negative_zero_k_rejected() {
    let v: serde_json::Value = serde_json::from_str(r#"{"lists":[["a"]],"k":-0.0}"#).unwrap();
    assert!(handle_op("rrf", &v).is_err());
}
