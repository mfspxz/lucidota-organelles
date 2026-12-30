use ref_label_propagation::{handle_op, manifest};
use serde_json::json;
fn tri() -> serde_json::Value {
    json!({"edges":[{"a":"a1","b":"a2"},{"a":"a2","b":"a3"},{"a":"a1","b":"a3"},{"a":"b1","b":"b2"},{"a":"b2","b":"b3"},{"a":"b1","b":"b3"},{"a":"a3","b":"b1"}]})
}
#[test]
fn valid_communities_and_score() {
    let o = handle_op("communities", &tri()).unwrap();
    assert_eq!(o["community_count"], json!(2));
    let mut inp = tri();
    inp["communities"] = json!([["a1", "a2", "a3"], ["b1", "b2", "b3"]]);
    let o = handle_op("score", &inp).unwrap();
    assert!((o["modularity"].as_f64().unwrap() - 0.357142857142857).abs() < 1e-9);
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let com = &m["contracts"][0]["input_schema"]["properties"];
    assert!(com.get("nodes").is_some() && com.get("max_iter").is_some());
    assert!(m["contracts"][1]["input_schema"]["properties"]
        .get("communities")
        .is_some());
}
#[test]
fn defect_exact_integer_weight_beyond_2pow53() {
    assert!(handle_op(
        "communities",
        &json!({"edges":[{"a":"a","b":"b","weight":9007199254740993u64}]})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"edges":[{"a":"a","b":"b","weight":9007199254740993u64}],"communities":[["a","b"]]})
    )
    .is_err());
}
#[test]
fn defect_node_identity_bounds_and_control() {
    assert!(handle_op("communities", &json!({"edges":[{"a":"a\nb","b":"b"}]})).is_err());
    assert!(handle_op(
        "communities",
        &json!({"edges":[{"a":"a","b":"b"}],"nodes":["n".repeat(4097)]})
    )
    .is_err());
    let e = handle_op(
        "score",
        &json!({"edges":[{"a":"a","b":"b"}],"communities":[["a","b","u".repeat(100_000)]]}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn defect_mistyped_optionals_not_masked_by_edges() {
    let e = handle_op("communities", &json!({"max_iter":"x"})).unwrap_err();
    assert!(e.message.contains("max_iter"), "{}", e.message);
    let e = handle_op("communities", &json!({"edges":"x","max_iter":0})).unwrap_err();
    assert!(e.message.contains("max_iter"), "{}", e.message);
    let e = handle_op("score", &json!({"communities":"x"})).unwrap_err();
    assert!(e.message.contains("communities"), "{}", e.message);
}
#[test]
fn guard_isolated_node_and_absent_weight() {
    let o = handle_op(
        "communities",
        &json!({"edges":[{"a":"a","b":"b"}],"nodes":["iso"]}),
    )
    .unwrap();
    assert!(o["labels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["node"] == json!("iso") && l["label"] == json!("iso")));
    let o = handle_op(
        "score",
        &json!({"edges":[{"a":"a","b":"b"}],"communities":[["a","b"]]}),
    )
    .unwrap();
    assert_eq!(o["total_weight"], json!(1.0));
}
