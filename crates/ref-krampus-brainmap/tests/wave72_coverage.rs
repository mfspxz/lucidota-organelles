use ref_krampus_brainmap::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_merge_master_brain_exact_preserved() {
    let o = handle_op(
        "full_features",
        &json!({"operator":{"a":9007199254740993u64},"psyche":{"a":2}}),
    )
    .unwrap();
    assert_eq!(o["features"]["a"], json!(2));
    let o = handle_op(
        "full_features",
        &json!({"operator":{"a":9007199254740993u64}}),
    )
    .unwrap();
    assert_eq!(o["features"]["a"], json!(9007199254740993u64));
    let m = handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":1.0}}),
    )
    .unwrap();
    assert_eq!(m["master"]["visceral_ratio"], json!(1.0));
    let b = handle_op("brain_xyz", &json!({"master":{"visceral_ratio":1.0}})).unwrap();
    assert_eq!(b["x"], json!(8.0));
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
    let mv = &m["contracts"][1]["input_schema"]["properties"];
    assert!(mv.get("features").is_some() && mv.get("text").is_some());
}
#[test]
fn defect_exact_integer_bound_in_projection() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":big}})
    )
    .is_err());
    assert!(handle_op("brain_xyz", &json!({"master":{"visceral_ratio":big}})).is_err());
}
#[test]
fn defect_feature_identity_and_count_cap_from_shape() {
    let mut sec = serde_json::Map::new();
    sec.insert("a".repeat(4097), json!(1));
    assert!(handle_op(
        "full_features",
        &json!({"operator":serde_json::Value::Object(sec)})
    )
    .is_err());
    let mut sec = serde_json::Map::new();
    sec.insert("a\nb".to_string(), json!(1));
    assert!(handle_op(
        "full_features",
        &json!({"operator":serde_json::Value::Object(sec)})
    )
    .is_err());
    let mut sec = serde_json::Map::new();
    for i in 0..100_001 {
        sec.insert(format!("k{i}"), json!(1));
    }
    sec.insert("zz_bad".to_string(), json!("x"));
    let e = handle_op(
        "full_features",
        &json!({"operator":serde_json::Value::Object(sec)}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("100000") || e.message.contains("cap"),
        "{}",
        e.message
    );
}
#[test]
fn defect_blank_text_does_not_bypass_features() {
    assert!(handle_op("master_vector", &json!({"text":"  ","features":"bad"})).is_err());
    assert!(handle_op(
        "master_vector",
        &json!({"text":"  ","features":{"unknown_feature":1}})
    )
    .is_err());
}
#[test]
fn guard_sparse_defaults_and_blank_text() {
    let m = handle_op("master_vector", &json!({"text":"  "})).unwrap();
    assert_eq!(m["master"], json!({}));
    let m = handle_op("master_vector", &json!({"features":{},"text":"hello"})).unwrap();
    assert_eq!(m["master"]["visceral_ratio"], json!(0.0));
    let b = handle_op("brain_xyz", &json!({"master":{}})).unwrap();
    assert_eq!(b, json!({"x":0.0,"y":0.0,"z":0.0}));
}
