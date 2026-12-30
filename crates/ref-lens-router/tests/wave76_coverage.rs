use ref_lens_router::{handle_op, manifest};
use serde_json::json;
fn inp() -> serde_json::Value {
    json!({"raw_command":"go","normalized_intent":"run","context":{"a":1}})
}
#[test]
fn valid_semantics_preserved76() {
    let v = handle_op("route_stub", &inp()).unwrap();
    assert_eq!(v["dry_run"], json!(false));
    assert_eq!(v["created_at"], json!(""));
    assert_eq!(v["db_check"]["checked"], json!(false));
    assert_eq!(v["ternary_vector"].as_array().unwrap().len(), 12);
    let mut i = inp();
    i["db_check"] = json!({"checked":true,"extra":[1,2]});
    i["created_at"] = json!("2026-12-29T00:00:00Z");
    let v = handle_op("route_stub", &i).unwrap();
    assert_eq!(v["db_check"]["extra"], json!([1, 2]));
    assert_eq!(v["created_at"], json!("2026-12-29T00:00:00Z"));
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "payload_hash",
            vec!["raw_command", "normalized_intent", "context"],
        ),
        (
            "primitive_id",
            vec!["raw_command", "normalized_intent", "context"],
        ),
        (
            "ternary_vector",
            vec!["raw_command", "normalized_intent", "context", "dims"],
        ),
        (
            "confidence",
            vec!["raw_command", "normalized_intent", "context"],
        ),
        (
            "route_stub",
            vec![
                "raw_command",
                "normalized_intent",
                "context",
                "dims",
                "dry_run",
                "created_at",
                "db_check",
            ],
        ),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo_bounds76() {
    let mut i = inp();
    i["created_at"] = json!("x".repeat(4097));
    assert!(handle_op("route_stub", &i).is_err());
    let mut i = inp();
    i["created_at"] = json!("2026\n12");
    assert!(handle_op("route_stub", &i).is_err());
    let mut i = inp();
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("confidence", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first76() {
    let e = handle_op("ternary_vector", &json!({"dims":"x"})).unwrap_err();
    assert!(e.message.contains("dims"), "{}", e.message);
    let e = handle_op("route_stub", &json!({"dry_run":"x"})).unwrap_err();
    assert!(e.message.contains("dry_run"), "{}", e.message);
    let e = handle_op("route_stub", &json!({"created_at":42})).unwrap_err();
    assert!(e.message.contains("created_at"), "{}", e.message);
}
#[test]
fn passthrough_total_budget76() {
    // each string under the 1M cap, together over a 1M total-char budget:
    // py_json materialized the whole context string for hashing, db_check cloned out
    let mut i = inp();
    i["context"] = json!({"a":"x".repeat(600_000),"b":"y".repeat(600_000)});
    assert!(handle_op("payload_hash", &i).is_err());
    let mut i = inp();
    i["db_check"] = json!({"a":"x".repeat(600_000),"b":"y".repeat(600_000)});
    assert!(handle_op("route_stub", &i).is_err());
}
#[test]
fn guard_property76() {
    let mut i = inp();
    i["dims"] = json!(32);
    let v = handle_op("ternary_vector", &i).unwrap();
    assert!(v["ternary_vector"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| [-1, 0, 1].contains(&x.as_i64().unwrap())));
    let p = handle_op("primitive_id", &inp()).unwrap()["primitive_id"]
        .as_i64()
        .unwrap();
    assert!((0..25).contains(&p));
    assert_eq!(
        handle_op("payload_hash", &inp()).unwrap(),
        handle_op("payload_hash", &inp()).unwrap()
    );
}
