//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_log_odds::{combine, convert, handle_op, manifest};
use serde_json::json;

#[test]
fn valid_combine_and_convert_preserved() {
    let o = combine(&json!({"prior_prob":0.1,"evidence":[
        {"name":"a","likelihood_ratio":9.0},
        {"name":"b test","likelihood_ratio":1.0/3.0}]}))
    .unwrap();
    assert!((o["posterior_prob"].as_f64().unwrap() - 0.25).abs() < 1e-12);
    let o = convert(&json!({"prob":0.75})).unwrap();
    assert!((o["odds"].as_f64().unwrap() - 3.0).abs() < 1e-12);
    let o = handle_op("convert", &json!({"log_odds":0.0})).unwrap();
    assert_eq!(o["prob"], 0.5);
}

#[test]
fn unknown_top_level_fields_rejected_and_schemas_closed() {
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":2.0}],"prior":0.5}))
    .is_err());
    assert!(convert(&json!({"prob":0.5,"odds":1.0})).is_err());
    for c in &manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}

#[test]
fn unknown_evidence_fields_rejected() {
    // a typo'd extra field on an evidence item was silently ignored
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":2.0,"weight":10.0}]}))
    .is_err());
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","sensitivity":0.9,"false_positive_rate":0.1,
         "observed":true,"likelihood_ratios":9.0}]}))
    .is_err());
}

#[test]
fn duplicate_evidence_names_rejected() {
    // the same named evidence twice double-counts under the stated
    // conditional-independence assumption; it was silently summed
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":"a","likelihood_ratio":9.0},
        {"name":"a","likelihood_ratio":9.0}]}))
    .is_err());
}

#[test]
fn padded_blank_or_control_names_rejected() {
    for name in [" a", "a ", "   ", "a\nb", ""] {
        assert!(
            combine(&json!({"prior_prob":0.5,"evidence":[
                {"name":name,"likelihood_ratio":2.0}]}))
            .is_err(),
            "{name:?}"
        );
    }
}

#[test]
fn name_bound_counts_chars_not_bytes() {
    // error text promised 1..=256 chars but bytes were counted, so a
    // 200-char name of 4-byte scalars was refused before wave61
    let name = "\u{1f980}".repeat(200);
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":name,"likelihood_ratio":2.0}]}))
    .is_ok());
    let name = "\u{1f980}".repeat(257);
    assert!(combine(&json!({"prior_prob":0.5,"evidence":[
        {"name":name,"likelihood_ratio":2.0}]}))
    .is_err());
}
