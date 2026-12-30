// Wave4 thin-coverage: ref-hard-truth had 1 manifest test / 464 src LOC.
use ref_hard_truth::handle_op;
use serde_json::json;

#[test]
fn softmax_sums_to_one_and_orders() {
    let r = handle_op("softmax", &json!({"scores":[1.0,2.0,3.0]})).unwrap();
    let p: Vec<f64> = r["probabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    assert!(p[0] < p[1] && p[1] < p[2]);
    let r = handle_op("softmax", &json!({"scores":[]})).unwrap();
    assert_eq!(r["probabilities"].as_array().unwrap().len(), 0);
}
#[test]
fn parse_vector_roundtrip_and_garbage_null() {
    let r = handle_op("parse_vector", &json!({"text":"[1, 2.5, -3]"})).unwrap();
    assert_eq!(r["vector"], json!([1.0, 2.5, -3.0]));
    let r = handle_op("parse_vector", &json!({"text":"not,numbers"})).unwrap();
    assert!(r["vector"].is_null());
    let r = handle_op("parse_vector", &json!({"text":""})).unwrap();
    assert!(r["vector"].is_null());
}
#[test]
fn parse_iso_epoch_known_instant() {
    let r = handle_op("parse_iso", &json!({"text":"1970-01-01T00:00:00Z"})).unwrap();
    assert_eq!(r["epoch"].as_f64().unwrap(), 0.0);
    let r = handle_op("parse_iso", &json!({"text":"1970-01-02"})).unwrap();
    assert_eq!(r["epoch"].as_f64().unwrap(), 86400.0);
}
#[test]
fn stable_hash_deterministic_and_sensitive() {
    let a = handle_op("stable_hash", &json!({"text":"lucidota"})).unwrap();
    let b = handle_op("stable_hash", &json!({"text":"lucidota"})).unwrap();
    let c = handle_op("stable_hash", &json!({"text":"lucidotb"})).unwrap();
    assert_eq!(a["hash"], b["hash"]);
    assert_ne!(a["hash"], c["hash"]);
}
#[test]
fn words_and_persona_label() {
    let r = handle_op("words", &json!({"text":"the quick brown fox"})).unwrap();
    assert!(r["words"].as_array().unwrap().len() >= 4);
    let r = handle_op(
        "persona_label",
        &json!({"text":"lucidota lucidota operator"}),
    )
    .unwrap();
    assert_eq!(r["label"], "lucidota");
    let r = handle_op("persona_label", &json!({"text":"nothing here"})).unwrap();
    assert_eq!(r["label"], "");
}
#[test]
fn lsm_score_identical_vectors_is_one() {
    let r = handle_op(
        "lsm_score",
        &json!({"a":{"pronoun":0.5},"b":{"pronoun":0.5}}),
    )
    .unwrap();
    assert!((r["score"].as_f64().unwrap() - 1.0).abs() < 1e-6);
}
#[test]
fn unknown_op_rejected() {
    assert!(handle_op("nope", &json!({})).is_err());
}
