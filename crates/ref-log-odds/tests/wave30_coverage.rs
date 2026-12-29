//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_log_odds::{combine, convert, handle_op};
use serde_json::json;

#[test]
fn sens_fpr_combined_exact() {
    // prior .2 (odds .25); LR 9 then LR .25 -> odds .5625 -> p .36
    let o = combine(&json!({"prior_prob":0.2,"evidence":[
        {"name":"t1","sensitivity":0.9,"false_positive_rate":0.1,"observed":true},
        {"name":"t2","sensitivity":0.8,"false_positive_rate":0.2,"observed":false}]}))
    .unwrap();
    assert!((o["posterior_prob"].as_f64().unwrap() - 0.36).abs() < 1e-12);
    assert!((o["evidence"][0]["likelihood_ratio"].as_f64().unwrap() - 9.0).abs() < 1e-12);
    assert!((o["evidence"][1]["likelihood_ratio"].as_f64().unwrap() - 0.25).abs() < 1e-12);
}

#[test]
fn lr_overflow_rejected() {
    // sens/fpr with subnormal fpr overflowed to inf LR (JSON null) before wave30
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"t","sensitivity":0.9,"false_positive_rate":5e-324,"observed":true}]}))
    .is_err());
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"t","sensitivity":0.9,"false_positive_rate":1e-320,"observed":true}]}))
    .is_err());
}

#[test]
fn evidence_and_name_bounded() {
    let many: Vec<serde_json::Value> = (0..10_001)
        .map(|i| json!({"name": format!("e{i}"), "likelihood_ratio": 1.0}))
        .collect();
    assert!(combine(&json!({"prior_prob":0.5,"evidence":many})).is_err());
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"x".repeat(257),"likelihood_ratio":2.0}]}))
    .is_err());
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"x".repeat(256),"likelihood_ratio":2.0}]}))
    .is_ok());
}

#[test]
fn convert_odds_overflow_rejected() {
    // exp(800) = inf serialized as JSON null before wave30
    assert!(convert(&json!({"log_odds": 800.0})).is_err());
    assert!(convert(&json!({"log_odds": 710.0})).is_err());
    let o = convert(&json!({"log_odds": 709.0})).unwrap();
    assert_eq!(o["prob"], 1.0);
    assert!(o["odds"].as_f64().unwrap().is_finite());
    let o = convert(&json!({"log_odds": -800.0})).unwrap();
    assert_eq!(o["prob"], 0.0);
    assert_eq!(o["odds"], 0.0);
}

#[test]
fn ambiguous_and_mistyped_rejected() {
    // observed present with the LR form was silently ignored before wave30
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":2.0,"observed":true}]}))
    .is_err());
    assert!(handle_op("combine", &json!([1])).is_err());
    assert!(handle_op("convert", &json!("x")).is_err());
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[42]})).is_err());
    assert!(combine(&json!({"prior_prob":true,"evidence":[
        {"name":"a","likelihood_ratio":2.0}]}))
    .is_err());
}

#[test]
fn extreme_lr_finite() {
    let o = combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":1e300}]}))
    .unwrap();
    assert!((o["posterior_log_odds"].as_f64().unwrap() - 690.7755278982137).abs() < 1e-9);
    assert_eq!(o["posterior_prob"], 1.0);
    let o = combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":1e-300}]}))
    .unwrap();
    let p = o["posterior_prob"].as_f64().unwrap();
    assert!(p > 0.0 && p < 1e-290, "{p}");
}
