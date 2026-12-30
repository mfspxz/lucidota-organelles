//! Wave68: closed schemas, exact values, padded cluster names,
//! max_distance ordering, cluster pair-work budget.
//! Composition: 1 valid + 5 defect + 0 guard/property.
use ref_perceptual_dedupe::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        handle_op("dhash", &json!({"values":[5,3,4,1,2]})).unwrap()["hash"],
        json!("10")
    );
    assert_eq!(
        handle_op("phash", &json!({"values":[10,0,10,0]})).unwrap()["hash"],
        json!(10)
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":10,"b":3})).unwrap()["hamming"],
        json!(2)
    );
    let c = handle_op("cluster", &json!({"hashes":{"a":0,"b":1,"c":255}})).unwrap();
    assert_eq!(c["n_hashes"], 3);
    assert_eq!(c["n_clusters"], 2);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let dhash = &manifest().contracts[0].input_schema;
    assert_eq!(dhash["properties"]["values"]["maxItems"], 100000);
    let cluster = &manifest().contracts[3].input_schema;
    assert!(cluster["properties"].get("hashes").is_some());
    assert_eq!(cluster["properties"]["max_distance"]["maximum"], 64);
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    // Rounded, big == big-1 and the dhash bit flips to 0.
    assert!(handle_op("dhash", &json!({"values":[big,9007199254740992u64]})).is_err());
    assert!(handle_op("phash", &json!({"values":[big,1]})).is_err());
}
#[test]
fn padded_cluster_name_rejected() {
    assert!(handle_op("cluster", &json!({"hashes":{" a":0,"a":1}})).is_err());
    assert!(handle_op("cluster", &json!({"hashes":{"a ":0}})).is_err());
}
#[test]
fn mistyped_max_distance_not_masked_by_hashes() {
    let e = handle_op("cluster", &json!({"hashes":"x","max_distance":"y"})).unwrap_err();
    assert!(e.message.contains("max_distance"), "{}", e.message);
}
#[test]
fn cluster_pair_work_budgeted() {
    // max_distance 0 with all-distinct hashes: every name scans every
    // existing head. 5000 names is ~12.5M pair checks, over budget.
    let mut hashes = serde_json::Map::new();
    for i in 0..5000u64 {
        hashes.insert(
            format!("h{i:05}"),
            json!(i.wrapping_mul(0x9e3779b97f4a7c15)),
        );
    }
    let e = handle_op("cluster", &json!({"hashes":hashes,"max_distance":0})).unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
}
