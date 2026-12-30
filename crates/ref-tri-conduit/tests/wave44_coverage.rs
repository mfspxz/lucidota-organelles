use ref_tri_conduit::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent data is empty, absent signal params keep defaults,
    // decide absent max_bytes defaults 1_500_000, temp<=0 standby kept
    let v = handle_op("signal_scores", &json!({})).unwrap();
    assert_eq!(v["size"], json!(0));
    let v = handle_op(
        "decide",
        &json!({"status_code":404,"mime":"image/png","observations":100,
                "standby_temperature":0}),
    )
    .unwrap();
    assert_eq!(v["action"], json!("standby"));
    assert_eq!(v["dormancy_probability"], json!(1.0));
    // mime matching stays case-insensitive substring
    let v = handle_op(
        "signal_scores",
        &json!({"data_text":"ab","status_code":200,"mime":"Text/HTML"}),
    )
    .unwrap();
    assert!(v["signal"].as_f64().unwrap() > 0.4);
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("signal_scores", &json!({"keyword_hitz":9})).is_err());
    // typo'd max_bytes silently defaulted in decide
    assert!(handle_op("decide", &json!({"observations":100,"max_byte":10})).is_err());
    assert!(handle_op("decide", &json!({"observations":100,"tie_threshol":9})).is_err());
    // cross-op signal params silently dropped in recovery
    assert!(handle_op(
        "recovery",
        &json!({"data_len":10,"max_bytes":100,"keyword_hits":3})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("signal_scores", &json!([1])).is_err());
}
#[test]
fn unbounded_and_ambiguous_data_rejected() {
    // data_text had no cap while data_len was capped at 10M
    assert!(handle_op(
        "signal_scores",
        &json!({"data_text":"x".repeat(10_000_001)})
    )
    .is_err());
    // two data sources: second silently ignored, even malformed
    assert!(handle_op(
        "signal_scores",
        &json!({"data_text":"ab","data_bytes":[999]})
    )
    .is_err());
    assert!(handle_op("signal_scores", &json!({"data_text":"ab","data_len":5})).is_err());
}
#[test]
fn mistyped_standby_temperature_validated_always() {
    // burst path never read standby_temperature: mistyped value ignored
    assert!(handle_op(
        "decide",
        &json!({"data_text":"ab","status_code":200,"mime":"application/json",
                "keyword_hits":4,"structural_links":16,"observations":100000,
                "standby_temperature":"hot"})
    )
    .is_err());
    assert!(handle_op(
        "decide",
        &json!({"observations":100,"standby_temperature":null})
    )
    .is_err());
}
#[test]
fn numeric_edges_epsilon_finite() {
    // range_r^2 overflowed: epsilon inf serialized as null
    let v = handle_op("decide", &json!({"observations":100,"range_r":1e308})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap().is_finite());
    // 1/delta overflowed for subnormal delta: epsilon inf/null
    let v = handle_op("decide", &json!({"observations":100,"delta":5e-324})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap().is_finite());
    assert!(
        !v["confidence_gap"].as_f64().unwrap().is_sign_negative()
            || v["confidence_gap"].as_f64().unwrap() != 0.0
    );
}
