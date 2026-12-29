//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_fellegi_sunter::{classify, handle_op, score};
use serde_json::json;

#[test]
fn mixed_agreement_exact() {
    // w = log2(90) + log2(0.05/0.999); LR = 4.5045...; prior .01
    let o = score(&json!({"prior_match_prob":0.01,"fields":[
        {"name":"surname","m":0.9,"u":0.01,"agree":true},
        {"name":"dob","m":0.95,"u":0.001,"agree":false}]}))
    .unwrap();
    assert!((o["total_weight"].as_f64().unwrap() - 2.171368418311981).abs() < 1e-12);
    assert!((o["likelihood_ratio"].as_f64().unwrap() - 4.504504504504504).abs() < 1e-12);
    assert!((o["posterior_match_prob"].as_f64().unwrap() - 0.043519888589085204).abs() < 1e-12);
}

#[test]
fn weight_and_lr_overflow_rejected() {
    // m/u with subnormal u overflowed to inf weight (JSON null) before wave30
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"x","m":0.9,"u":5e-324,"agree":true}]}))
    .is_err());
    // finite weights whose sum overflows 2^W
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"a","m":0.9999999999999999,"u":1e-300,"agree":true},
        {"name":"b","m":0.9999999999999999,"u":1e-300,"agree":true}]}))
    .is_err());
}

#[test]
fn fields_and_pairs_bounded() {
    let fields: Vec<serde_json::Value> = (0..1025)
        .map(|i| json!({"name": format!("f{i}"), "m": 0.9, "u": 0.1, "agree": true}))
        .collect();
    assert!(score(&json!({"prior_match_prob":0.5,"fields":fields})).is_err());
    let pairs: Vec<serde_json::Value> = (0..10_001)
        .map(|i| {
            json!({"id": format!("p{i}"),
            "fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]})
        })
        .collect();
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":pairs})).is_err());
}

#[test]
fn id_and_name_shape() {
    let f = json!([{"name":"f","m":0.9,"u":0.1,"agree":true}]);
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":[{"id":"","fields":f}]})).is_err());
    assert!(classify(
        &json!({"upper":10.0,"lower":0.0,"pairs":[{"id":"x".repeat(257),"fields":f}]})
    )
    .is_err());
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"x".repeat(257),"m":0.9,"u":0.1,"agree":true}]}))
    .is_err());
    // duplicate field names double-count one field silently
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"f","m":0.9,"u":0.1,"agree":true},
        {"name":"f","m":0.9,"u":0.1,"agree":true}]}))
    .is_err());
}

#[test]
fn classify_boundaries_exact() {
    // w=1 exactly (m .5 u .25 agree); w=-1 exactly (m .75 u .5 disagree)
    let o = classify(&json!({"upper":1.0,"lower":-1.0,"pairs":[
        {"id":"a","fields":[{"name":"f","m":0.5,"u":0.25,"agree":true}]},
        {"id":"b","fields":[{"name":"f","m":0.75,"u":0.5,"agree":false}]},
        {"id":"c","fields":[{"name":"f","m":0.5,"u":0.5,"agree":true}]}]}))
    .unwrap();
    assert_eq!(o["pairs"][0]["class"], "match");
    assert_eq!(o["pairs"][0]["total_weight"], 1.0);
    assert_eq!(o["pairs"][1]["class"], "non_match");
    assert_eq!(o["pairs"][1]["total_weight"], -1.0);
    assert_eq!(o["pairs"][2]["class"], "possible");
    assert_eq!(o["counts"], json!({"match":1,"possible":1,"non_match":1}));
}

#[test]
fn non_object_and_mistyped_rejected() {
    assert!(handle_op("score", &json!([1])).is_err());
    assert!(handle_op("classify", &json!("x")).is_err());
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":[42]})).is_err());
    assert!(classify(&json!({"upper":true,"lower":0.0,"pairs":[
        {"id":"a","fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]}]}))
    .is_err());
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"f","m":0.9,"u":0.1,"agree":"yes"}]}))
    .is_err());
}
