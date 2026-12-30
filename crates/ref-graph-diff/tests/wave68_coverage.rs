//! Wave68: closed schemas, colon-ambiguous identities, empty-partition
//! cap hole, identity length cap.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_graph_diff::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "diff",
        &json!({"old":{"p":{"a":["h1"],"b":["h2"]}},
                "new":{"p":{"a":["h1"],"c":["h3"]}}}),
    )
    .unwrap();
    assert_eq!(out["identical"], false);
    assert_eq!(out["added"], json!(["p:c"]));
    assert_eq!(out["removed"], json!(["p:b"]));
    assert_eq!(out["exit_code"], 2);
    let same = handle_op("diff", &json!({"old":{},"new":{}})).unwrap();
    assert_eq!(same["identical"], true);
    assert_eq!(same["exit_code"], 0);
}
#[test]
fn schema_closed_fields_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let diff = &manifest().contracts[0].input_schema;
    assert!(diff["properties"].get("old").is_some());
    assert!(diff["properties"].get("new").is_some());
    assert!(manifest().contracts[1].input_schema["properties"]
        .get("identical")
        .is_some());
}
#[test]
fn colon_ambiguous_identity_rejected() {
    // "a:b"+"c" and "a"+"b:c" both render as "a:b:c" in the detail
    // lists; the encoding cannot tell them apart.
    assert!(handle_op(
        "diff",
        &json!({"old":{},"new":{"a:b":{"c":["h"]},"a":{"b:c":["h"]}}})
    )
    .is_err());
    assert!(handle_op("diff", &json!({"old":{"p":{"a:b":["h"]}},"new":{}})).is_err());
}
#[test]
fn empty_partitions_count_toward_cap() {
    // Cap counted only ids/attrs: 100001 empty partitions sailed
    // through a 100000-entry cap.
    let mut old = serde_json::Map::new();
    for i in 0..100_001 {
        old.insert(format!("p{i}"), json!({}));
    }
    assert!(handle_op("diff", &json!({"old":old,"new":{}})).is_err());
}
#[test]
fn oversized_identity_rejected() {
    let big = "i".repeat(4097);
    assert!(handle_op("diff", &json!({"old":{"p":{big.clone():["h"]}},"new":{}})).is_err());
    assert!(handle_op("diff", &json!({"old":{"p":{"a":[big]}},"new":{}})).is_err());
}
#[test]
fn guard_multiplicity_and_exit_code() {
    let out = handle_op(
        "diff",
        &json!({"old":{"p":{"a":["h","h"]}},"new":{"p":{"a":["h"]}}}),
    )
    .unwrap();
    assert_eq!(out["multiplicity"], json!(["p:a"]));
    assert_eq!(out["changed_count"], 0);
    assert_eq!(
        handle_op("exit_code", &json!({"identical":true})).unwrap()["exit_code"],
        0
    );
}
