use ref_beta_record_linkage::{handle_op, manifest};
use serde_json::{json, Value};
#[test]
fn valid_semantics_preserved74() {
    let o = handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":3,"nonmatches":1}),
    )
    .unwrap();
    assert!((o["posterior_mean"].as_f64().unwrap() - 4.0 / 6.0).abs() < 1e-12);
    assert_eq!(o["level"], json!(0.95));
    let o = handle_op(
        "evidence",
        &json!({"alpha":1,"beta":9,"fields":[{"name":"s","m":0.9,"u":0.01,"agree":true}]}),
    )
    .unwrap();
    assert_eq!(o["beta_binomial"], Value::Null);
    assert!((o["posterior_match_prob"].as_f64().unwrap() - 10.0 / 11.0).abs() < 1e-12);
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let post = &m["contracts"][0]["input_schema"];
    assert!(post["properties"].get("level").is_some());
    let ev = &m["contracts"][1]["input_schema"];
    assert!(ev["properties"].get("trials").is_some());
    assert!(ev["properties"].get("batch_matches").is_some());
    assert!(ev["properties"].get("fields").is_some());
}
#[test]
fn numeric_exact_and_overflow74() {
    // integer beyond 2^53 rounded through as_f64 and echoed rounded
    assert!(handle_op("evidence", &json!({"alpha":9007199254740993u64,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}]})).is_err());
    assert!(handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}],"trials":9007199254740993u64,"batch_matches":0})).is_err());
    // a+b overflowed: prior predictive collapsed to 0 instead of 1/2
    let o = handle_op(
        "evidence",
        &json!({"alpha":1e308,"beta":1e308,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}]}),
    )
    .unwrap();
    assert!((o["prior_predictive_match_prob"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    assert!((o["posterior_match_prob"].as_f64().unwrap() - 0.9).abs() < 1e-12);
    // log-LR finite but exp overflowed: finite posterior was rejected
    let fields: Vec<_> = (0..110)
        .map(|i| json!({"name":format!("f{i}"),"m":0.999,"u":0.001,"agree":true}))
        .collect();
    let o = handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":fields})).unwrap();
    assert!(o["posterior_match_prob"].as_f64().unwrap() > 0.999999);
    assert_eq!(o["likelihood_ratio"], Value::Null);
    assert!(o["log_likelihood_ratio"].as_f64().unwrap().is_finite());
}
#[test]
fn identity_and_echo_bounds74() {
    let long = "x".repeat(4097);
    assert!(handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":long,"m":0.9,"u":0.1,"agree":true}]})
    )
    .is_err());
    assert!(handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"a\nb","m":0.9,"u":0.1,"agree":true}]})
    )
    .is_err());
    let mut inp = json!({"alpha":1,"beta":1,"matches":0,"nonmatches":0});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("posterior", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn optional_first_masking74() {
    let e = handle_op("posterior", &json!({"level":"x"})).unwrap_err();
    assert!(e.message.contains("level"), "{}", e.message);
    let e = handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[],"trials":"x","batch_matches":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("trials"), "{}", e.message);
    let e = handle_op("evidence", &json!({"fields":[],"batch_matches":"x"})).unwrap_err();
    assert!(e.message.contains("batch_matches"), "{}", e.message);
}
#[test]
fn guard_property74() {
    for k in 0..=5u64 {
        let o = handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}],"trials":5,"batch_matches":k})).unwrap();
        assert!((o["beta_binomial"]["marginal"].as_f64().unwrap() - 1.0 / 6.0).abs() < 1e-12);
    }
    let o = handle_op(
        "posterior",
        &json!({"alpha":1,"beta":9,"matches":0,"nonmatches":0}),
    )
    .unwrap();
    assert_eq!(o["posterior_mode"], Value::Null);
    let ci = o["credible_interval"].as_array().unwrap();
    assert!(ci[0].as_f64().unwrap() <= o["median"].as_f64().unwrap());
    assert!(o["median"].as_f64().unwrap() <= ci[1].as_f64().unwrap());
}
