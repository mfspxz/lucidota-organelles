use ref_entropic_damper::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn features_and_weights_exact() {
    let out = handle_op("features", &json!({"text": "evidence plan pause"})).unwrap();
    assert_eq!(
        out["features"],
        json!({"EVIDENCE": 1, "PLANNING": 1, "DELAY": 1})
    );
    approx(out["shannon_entropy"].as_f64().unwrap(), 3.0f64.ln());
    approx(
        out["normalised_entropy"].as_f64().unwrap(),
        3.0f64.ln() / 7.0f64.ln(),
    );
    let empty = handle_op("features", &json!({"text": "zzz"})).unwrap();
    assert_eq!(empty["features"], json!({}));
    assert_eq!(empty["shannon_entropy"], json!(0.0));
    let w = handle_op("weights", &json!({"classifications": ["a", "a", "b", "c"]})).unwrap();
    assert_eq!(w["weights"], json!({"a": 0.5, "b": 0.25, "c": 0.25}));
    assert_eq!(
        handle_op("weights", &json!({"classifications": []})).unwrap()["weights"],
        json!({})
    );
}

#[test]
fn pruning_and_hybrid_exact() {
    let p = handle_op("pruning", &json!({"t": 0})).unwrap();
    assert_eq!(p["probability"], json!(0.9));
    let p = handle_op("pruning", &json!({"t": 20, "lam": 0.9, "alpha": 0.05})).unwrap();
    approx(p["probability"].as_f64().unwrap(), 0.33109149705429813);
    let h = handle_op(
        "hybrid_likelihood",
        &json!({"raw_likelihood": 2, "t": 0,
        "classification_weight": 0.5, "entropy_factor": 0.5}),
    )
    .unwrap();
    approx(h["likelihood"].as_f64().unwrap(), 1.55);
    let h = handle_op(
        "hybrid_likelihood",
        &json!({"raw_likelihood": 2, "t": 10,
        "classification_weight": 0.5, "entropy_factor": 0.5}),
    )
    .unwrap();
    approx(h["likelihood"].as_f64().unwrap(), 1.7270612031293149);
}

#[test]
fn update_and_sequence_exact() {
    // Empty evidence text => entropy 0 => ell = raw = 3; 0.5*3/(1.5+0.5)=0.75.
    let out = handle_op(
        "update",
        &json!({
        "hypothesis": {"id": "h1", "prior": 0.5, "posterior": 0, "evidence_ids": ["e0"]},
        "evidence": {"id": "e1", "classification": "X", "text": ""},
        "raw_likelihood": 3, "t": 0, "class_weights": {"X": 1.0}}),
    )
    .unwrap();
    assert_eq!(out["posterior"], json!(0.75));
    assert_eq!(out["evidence_ids"], json!(["e0", "e1"]));
    // Sequence sorts by timestamp: e1 (t=1, raw 3) before e2 (t=2, raw 1).
    let seq = handle_op(
        "sequence",
        &json!({
        "hypothesis_id": "h1", "prior": 0.5,
        "evidences": [
            {"id": "e2", "classification": "X", "text": "", "timestamp": 2},
            {"id": "e1", "classification": "X", "text": "", "timestamp": 1}],
        "raw_likelihoods": [3, 1]}),
    )
    .unwrap();
    assert_eq!(seq["posterior"], json!(0.75));
    assert_eq!(seq["evidence_ids"], json!(["e1", "e2"]));
}

#[test]
fn pruning_hybrid_ranges_rejected() {
    // Negative lam emitted a negative "probability"; negative t/alpha
    // inverted the decay; weight/entropy outside [0,1] broke damping.
    assert!(handle_op("pruning", &json!({"t": 0, "lam": -0.5})).is_err());
    assert!(handle_op("pruning", &json!({"t": 0, "lam": 2})).is_err());
    assert!(handle_op("pruning", &json!({"t": -1})).is_err());
    assert!(handle_op("pruning", &json!({"t": 0, "alpha": -1})).is_err());
    assert!(handle_op("hybrid_likelihood", &json!({"raw_likelihood": -1, "t": 0})).is_err());
    assert!(handle_op(
        "hybrid_likelihood",
        &json!({"raw_likelihood": 1, "t": 0,
        "classification_weight": 2, "entropy_factor": 0.5})
    )
    .is_err());
    assert!(handle_op(
        "hybrid_likelihood",
        &json!({"raw_likelihood": 1, "t": 0,
        "classification_weight": 0.5, "entropy_factor": -1})
    )
    .is_err());
    assert!(handle_op("weights", &json!({"classifications": ["a", ""]})).is_err());
    assert!(handle_op("weights", &json!({"classifications": ["a", 7]})).is_err());
}

#[test]
fn update_mistypes_rejected_not_zeroed() {
    let base = |hyp: serde_json::Value, ev: serde_json::Value| {
        handle_op(
            "update",
            &json!({
        "hypothesis": hyp, "evidence": ev, "raw_likelihood": 3, "t": 0,
        "class_weights": {"X": 1.0}}),
        )
    };
    let hyp = json!({"id": "h1", "prior": 0.5, "evidence_ids": []});
    let ev = json!({"id": "e1", "classification": "X", "text": ""});
    assert!(base(hyp.clone(), ev.clone()).is_ok());
    assert!(base(json!({"id": "h1", "prior": "high"}), ev.clone()).is_err());
    assert!(base(json!({"id": "h1", "prior": 2}), ev.clone()).is_err());
    assert!(base(json!({"id": "h1", "prior": -0.5}), ev.clone()).is_err());
    assert!(base(
        json!({"id": "h1", "prior": 0.5, "posterior": 2}),
        ev.clone()
    )
    .is_err());
    // Mistyped evidence_ids must not silently drop recorded history.
    assert!(base(
        json!({"id": "h1", "prior": 0.5, "evidence_ids": "e0"}),
        ev.clone()
    )
    .is_err());
    assert!(base(
        json!({"id": "h1", "prior": 0.5, "evidence_ids": ["e0", 7]}),
        ev.clone()
    )
    .is_err());
    assert!(base(
        json!({"id": "h1", "prior": 0.5, "evidence_ids": ["e1"]}),
        ev.clone()
    )
    .is_err());
    assert!(base(hyp.clone(), json!({"classification": "X", "text": ""})).is_err());
    assert!(base(
        hyp.clone(),
        json!({"id": "", "classification": "X", "text": ""})
    )
    .is_err());
    assert!(base(
        hyp.clone(),
        json!({"id": "e1", "classification": 7, "text": ""})
    )
    .is_err());
    assert!(base(hyp, json!({"id": "e1", "classification": "X", "text": 7})).is_err());
    // class_weights values are probabilities/weights in [0,1].
    assert!(handle_op(
        "update",
        &json!({
        "hypothesis": {"id": "h1", "prior": 0.5},
        "evidence": {"id": "e1", "classification": "X", "text": "evidence"},
        "raw_likelihood": 3, "t": 0, "class_weights": {"X": 5}})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({
        "hypothesis": {"id": "h1", "prior": 0.5},
        "evidence": {"id": "e1", "classification": "X", "text": ""},
        "raw_likelihood": -1, "t": 0, "class_weights": {"X": 1.0}})
    )
    .is_err());
}

#[test]
fn sequence_mistypes_and_short_likelihoods_rejected() {
    let seq = |patch: serde_json::Value| {
        let mut input = json!({"hypothesis_id": "h1", "prior": 0.5,
            "evidences": [{"id": "e1", "classification": "X", "text": "", "timestamp": 1}],
            "raw_likelihoods": [3]});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        handle_op("sequence", &input)
    };
    assert!(seq(json!({})).is_ok());
    // Short raw_likelihoods indexed out of bounds (panic) pre-fix.
    assert!(seq(json!({"raw_likelihoods": []})).is_err());
    assert!(seq(json!({"raw_likelihoods": [3, 1]})).is_err());
    assert!(seq(json!({"raw_likelihoods": [-1]})).is_err());
    assert!(seq(json!({"raw_likelihoods": ["3"]})).is_err());
    assert!(seq(json!({"prior": 2})).is_err());
    assert!(seq(json!({"seed": "7", "raw_likelihoods": [3]})).is_err());
    assert!(seq(
        json!({"evidences": [{"id": "e1", "classification": "X", "text": "", "timestamp": "now"}]})
    )
    .is_err());
    assert!(seq(
        json!({"evidences": [{"id": "e1", "classification": "X", "text": "", "timestamp": -1}]})
    )
    .is_err());
    assert!(seq(json!({"evidences": [
        {"id": "e1", "classification": "X", "text": "", "timestamp": 1},
        {"id": "e1", "classification": "X", "text": "", "timestamp": 2}],
        "raw_likelihoods": [3, 1]}))
    .is_err());
}
