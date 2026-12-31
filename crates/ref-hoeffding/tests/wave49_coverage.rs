use ref_hoeffding::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("bound", &json!({"r":0.5,"n":100})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap() > 0.0);
    // Pre-existing explicit empty semantics.
    assert_eq!(
        handle_op("gini_coefficient", &json!({"values":[]})).unwrap()["gini_coefficient"],
        0.0
    );
    assert_eq!(
        handle_op("gini_impurity", &json!({"labels":[]})).unwrap()["gini_impurity"],
        0.0
    );
    let v = handle_op("hybrid", &json!({"gains":[],"n":100})).unwrap();
    assert_eq!(v["reason"], "no_candidates");
    let v = handle_op("streaming", &json!({"examples":[{"label":0}]})).unwrap();
    assert_eq!(v["reason"], "insufficient_examples");
}
#[test]
fn unknown_and_irrelevant_fields_rejected() {
    assert!(handle_op("bound", &json!({"r":0.5,"n":100,"bogus":1})).is_err());
    // delta/tie were parsed globally: valid-but-irrelevant on gini, and
    // tie_threshold silently validated-but-unused on bound.
    assert!(handle_op("gini_coefficient", &json!({"values":[1,2],"delta":0.1})).is_err());
    assert!(handle_op("bound", &json!({"r":0.5,"n":100,"tie_threshold":0.1})).is_err());
    assert!(handle_op("bound", &json!([1])).is_err(), "non-object");
    assert_eq!(
        handle_op("boundd", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn unbounded_collections_capped() {
    assert!(handle_op("gini_coefficient", &json!({"values":vec![1.0;100_001]})).is_err());
    assert!(handle_op("gini_impurity", &json!({"labels":vec![0;100_001]})).is_err());
    assert!(handle_op("hybrid", &json!({"gains":vec![0.1;100_001],"n":100})).is_err());
    let examples: Vec<_> = (0..100_001).map(|_| json!({"label":0})).collect();
    assert!(handle_op("streaming", &json!({"examples":examples})).is_err());
}
#[test]
fn overflow_not_null_and_negative_zero_normalized() {
    // Wave79: r^2 overflow had a finite epsilon (scaled fallback);
    // genuine cases below stay rejected. Assertion adjusted.
    let v = handle_op("bound", &json!({"r":1e308,"n":100})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap().is_finite());
    // Wave112: subnormal delta had a finite epsilon (-ln(delta));
    // the old rejection encoded the ln(1/delta) overflow defect.
    let v = handle_op("bound", &json!({"r":0.5,"delta":5e-324,"n":100})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap().is_finite());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain":1e308,
        "second_best_gain":-1e308,"n":100})
    )
    .is_err());
    // Wave79: total overflow, coefficient scale-invariant (= 0).
    assert_eq!(
        handle_op("gini_coefficient", &json!({"values":[1e308,1e308]})).unwrap()
            ["gini_coefficient"],
        json!(0.0)
    );
    let v = handle_op(
        "should_split",
        &json!({"best_gain":-0.0,
        "second_best_gain":0.0,"n":100}),
    )
    .unwrap();
    assert_eq!(v["gain_gap"].as_f64().unwrap().signum(), 1.0);
}
#[test]
fn streaming_identity_and_unknown_fields() {
    // Padded/blank feature ids were distinct identities.
    let ex = |f: &str| {
        json!({"examples":[
        {"label":0,"features":{f:0}},{"label":1,"features":{f:1}}]})
    };
    assert!(handle_op("streaming", &ex(" f")).is_err());
    assert!(handle_op("streaming", &ex("")).is_err());
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"bogus":1},{"label":1}]})
    )
    .is_err());
}
#[test]
fn streaming_feature_work_and_consistency() {
    // Total feature entries unbounded; gains expanded parent per feature.
    let feats: serde_json::Map<String, serde_json::Value> =
        (0..200).map(|i| (format!("f{i}"), json!(0))).collect();
    let examples: Vec<_> = (0..1000)
        .map(|_| json!({"label":0,"features":feats}))
        .collect();
    assert!(handle_op("streaming", &json!({"examples":examples})).is_err());
    // Inconsistent feature sets silently biased gains vs full parent.
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"features":{"f":0}},{"label":1,"features":{"g":1}},
        {"label":0,"features":{"f":1}},{"label":1,"features":{"g":0}}]})
    )
    .is_err());
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"features":{"f":0}},{"label":1}]})
    )
    .is_err());
}
