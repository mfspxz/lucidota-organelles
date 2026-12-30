use ref_entropic_damper::handle_op;
use serde_json::json;
fn update_base() -> serde_json::Value {
    json!({"hypothesis": {"id": "h1", "prior": 0.5, "evidence_ids": []},
           "evidence": {"id": "e1", "classification": "X", "text": ""},
           "raw_likelihood": 3, "t": 0, "class_weights": {"X": 1.0}})
}

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("update", &update_base()).unwrap();
    assert_eq!(r["posterior"], json!(0.75));
    // Empty classifications / featureless text preserved.
    assert_eq!(
        handle_op("weights", &json!({"classifications": []})).unwrap()["weights"],
        json!({})
    );
    assert_eq!(
        handle_op("features", &json!({"text": ""})).unwrap()["features"],
        json!({})
    );
    // Extra class_weights entries are passthrough.
    let mut inp = update_base();
    inp["class_weights"] = json!({"X": 1.0, "Y": 0.5});
    assert!(handle_op("update", &inp).is_ok());
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("features", &json!({"text": "plan", "texts": "x"})).is_err());
    assert!(handle_op("pruning", &json!({"t": 0, "lambda": 0.5})).is_err());
    let mut inp = update_base();
    inp["hypothesis"]["priors"] = json!(0.5);
    assert!(handle_op("update", &inp).is_err());
    let mut inp = update_base();
    inp["evidence"]["texts"] = json!("x");
    assert!(handle_op("update", &inp).is_err());
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id": "h1", "evidences": [
            {"id": "e1", "classification": "X", "text": "", "timestamp": 1, "ts": 1}],
            "raw_likelihoods": [3]})
    )
    .is_err());
    assert!(handle_op("weights", &json!([1, 2])).is_err());
}

#[test]
fn padded_identities_and_missing_class_weight() {
    let mut inp = update_base();
    inp["hypothesis"]["id"] = json!(" h1");
    assert!(handle_op("update", &inp).is_err());
    let mut inp = update_base();
    inp["evidence"]["id"] = json!("e1 ");
    assert!(handle_op("update", &inp).is_err());
    // Padded classification missed its class weight (silently w_c=0).
    let mut inp = update_base();
    inp["evidence"]["classification"] = json!(" X");
    inp["evidence"]["text"] = json!("evidence plan");
    assert!(handle_op("update", &inp).is_err());
    // Classification absent from class_weights silently w_c=0.
    let mut inp = update_base();
    inp["evidence"]["classification"] = json!("Y");
    inp["evidence"]["text"] = json!("evidence plan");
    assert!(handle_op("update", &inp).is_err());
    // Padded/blank class_weights keys.
    let mut inp = update_base();
    inp["class_weights"] = json!({"X": 1.0, " Y": 0.5});
    assert!(handle_op("update", &inp).is_err());
    // Padded classifications counted as distinct classes in weights.
    assert!(handle_op("weights", &json!({"classifications": ["a", " a"]})).is_err());
    // Padded evidence_ids distinct from canonical id (duplicate recording).
    let mut inp = update_base();
    inp["hypothesis"]["evidence_ids"] = json!([" e1"]);
    assert!(handle_op("update", &inp).is_err());
}

#[test]
fn sequence_ambiguity_and_empty_rejected() {
    // Both seed and raw_likelihoods: supplied values silently ignored.
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id": "h1", "seed": 7, "raw_likelihoods": [3],
                "evidences": [{"id": "e1", "classification": "X", "text": "", "timestamp": 1}]})
    )
    .is_err());
    // Empty evidences vacuously returned prior as posterior.
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id": "h1", "prior": 0.5, "evidences": [], "raw_likelihoods": []})
    )
    .is_err());
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id": " h1", "evidences": [
            {"id": "e1", "classification": "X", "text": "", "timestamp": 1}],
            "raw_likelihoods": [3]})
    )
    .is_err());
}

#[test]
fn neg_zero_normalized() {
    let r = handle_op("pruning", &json!({"t": 0, "lam": -0.0})).unwrap();
    assert_eq!(r["probability"].to_string(), "0.0");
    let mut inp = update_base();
    inp["hypothesis"]["prior"] = json!(-0.0);
    let r = handle_op("update", &inp).unwrap();
    assert_eq!(r["prior"].to_string(), "0.0");
    assert!(!r.to_string().contains("-0.0"), "{r}");
}

#[test]
fn unbounded_inputs_capped() {
    // Text above 1M chars (7 regex scans).
    let text = "x".repeat(1_000_001);
    assert!(handle_op("features", &json!({"text": text})).is_err());
    // Classifications above 100k.
    let classes: Vec<_> = (0..100001).map(|_| json!("a")).collect();
    assert!(handle_op("weights", &json!({"classifications": classes})).is_err());
    // Evidences above 10k (ids vector cloned per update: quadratic).
    let evs: Vec<_> = (0..10001)
        .map(|i| json!({"id": format!("e{i}"), "classification": "X", "text": "", "timestamp": i}))
        .collect();
    let raws: Vec<_> = (0..10001).map(|_| json!(1)).collect();
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id": "h1", "evidences": evs, "raw_likelihoods": raws})
    )
    .is_err());
}
