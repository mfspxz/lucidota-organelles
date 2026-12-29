use ref_tri_conduit::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
#[test]
fn signal_scores_exact() {
    let v = handle_op(
        "signal_scores",
        &json!({"data_text":"ab","status_code":200,
        "mime":"application/json","keyword_hits":2,"structural_links":3}),
    )
    .unwrap();
    close(v["signal"].as_f64().unwrap(), 0.6633102048111352);
    close(v["noise"].as_f64().unwrap(), 0.5425);
    close(v["byte_entropy"].as_f64().unwrap(), 0.125);
    assert_eq!(v["size"], json!(2));
}
#[test]
fn signal_scores_empty_exact() {
    let v = handle_op(
        "signal_scores",
        &json!({"status_code":404,"mime":"image/png"}),
    )
    .unwrap();
    close(v["signal"].as_f64().unwrap(), 0.12);
    close(v["noise"].as_f64().unwrap(), 0.7);
    assert_eq!(v["size"], json!(0));
}
#[test]
fn recovery_exact() {
    let v = handle_op("recovery", &json!({"data_len":100,"max_bytes":100})).unwrap();
    close(v["recovery_priority"].as_f64().unwrap(), 0.4360405944475236);
    let v = handle_op(
        "recovery",
        &json!({"data_len":0,"max_bytes":100,"parse_error":true}),
    )
    .unwrap();
    close(
        v["recovery_priority"].as_f64().unwrap(),
        0.17708209103853378,
    );
}
#[test]
fn decide_burst_exact() {
    // signal-noise gap with rich payload, many observations => epsilon tiny
    let v = handle_op(
        "decide",
        &json!({"data_text":"ab","status_code":200,
        "mime":"application/json","keyword_hits":4,"structural_links":16,
        "observations":100000}),
    )
    .unwrap();
    assert_eq!(v["action"], json!("burst"));
    assert_eq!(v["reason"], json!("gap_exceeds_bound"));
    close(v["dormancy_probability"].as_f64().unwrap(), 0.0);
}
#[test]
fn decide_standby_and_recover_exact() {
    let v = handle_op(
        "decide",
        &json!({"status_code":404,"mime":"image/png",
        "observations":100}),
    )
    .unwrap();
    assert_eq!(v["action"], json!("standby"));
    assert_eq!(v["reason"], json!("hoeffding_wait"));
    close(v["epsilon"].as_f64().unwrap(), 0.23992629560940407);
    // dormancy = 1-exp(-(0.7-0.12)/0.35)
    close(
        v["dormancy_probability"].as_f64().unwrap(),
        1.0 - (-(0.58f64) / 0.35).exp(),
    );
    let v = handle_op("decide", &json!({"observations":100,"parse_error":true})).unwrap();
    assert_eq!(v["action"], json!("recover"));
    assert_eq!(v["reason"], json!("serpentina_recovery"));
}
#[test]
fn defect_malformed_rejected_not_wrap_or_default() {
    // data_bytes wrapped modulo 256 / non-ints became 0
    assert!(handle_op("signal_scores", &json!({"data_bytes":[256]})).is_err());
    assert!(handle_op("signal_scores", &json!({"data_bytes":[-1]})).is_err());
    assert!(handle_op("signal_scores", &json!({"data_bytes":[1.5]})).is_err());
    // data_len negative silently empty; huge allocation
    assert!(handle_op("signal_scores", &json!({"data_len":-1})).is_err());
    assert!(handle_op("signal_scores", &json!({"data_len":100000000})).is_err());
    assert!(handle_op("signal_scores", &json!({"data_text":42})).is_err());
    // negative keyword/link counts dragged scores below the no-hit baseline
    assert!(handle_op("signal_scores", &json!({"keyword_hits":-4})).is_err());
    assert!(handle_op("signal_scores", &json!({"structural_links":-4})).is_err());
    assert!(handle_op("signal_scores", &json!({"status_code":"200"})).is_err());
    assert!(handle_op("signal_scores", &json!({"mime":42})).is_err());
    // recovery/decide parameter defaults hid malformed values
    assert!(handle_op("recovery", &json!({"data_len":10,"max_bytes":0})).is_err());
    assert!(handle_op(
        "recovery",
        &json!({"data_len":10,"max_bytes":100,"parse_error":"yes"})
    )
    .is_err());
    assert!(handle_op("decide", &json!({"observations":0})).is_err());
    assert!(handle_op("decide", &json!({"observations":100,"tie_threshold":-1})).is_err());
    assert!(handle_op("decide", &json!({"observations":100,"max_bytes":0})).is_err());
}
