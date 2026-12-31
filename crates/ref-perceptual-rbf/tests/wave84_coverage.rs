use ref_perceptual_rbf::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_preserved() {
    let r = handle_op("euclidean", &json!({"a":[0.0,0.0],"b":[3.0,4.0]})).unwrap();
    assert_eq!(r["distance"], json!(5.0));
    let r = handle_op("signal_scores", &json!({"data":"hello","mime":"text/html"})).unwrap();
    assert!(r["signal"].as_f64().unwrap() > 0.0);
}
#[test]
fn guard_phash_hamming() {
    assert_eq!(
        handle_op("hamming", &json!({"a":"255","b":0})).unwrap()["distance"],
        json!(8)
    );
    assert!(handle_op("solve_linear", &json!({"A":[[1e-308]],"b":[1e308]})).is_err());
}
#[test]
fn defect_schema_closed_required_match() {
    for c in manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    let decide = m.contracts.iter().find(|c| c.op == "decide").unwrap();
    assert!(!decide.input_schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "observations"));
    let fit = m.contracts.iter().find(|c| c.op == "fit_predict").unwrap();
    assert!(!fit.input_schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "h"));
}
#[test]
fn defect_echo_and_mime_identity() {
    let k = "x".repeat(5000);
    assert!(
        handle_op("phash", &json!({"values":[1],k:1}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(
        handle_op(&"y".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(handle_op("signal_scores", &json!({"size":10,"mime":"m".repeat(5000)})).is_err());
    assert!(handle_op("signal_scores", &json!({"size":10,"mime":"text\u{1}/html"})).is_err());
}
#[test]
fn defect_exact_integer_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("phash", &json!({"values":[big]})).is_err());
    assert!(handle_op("euclidean", &json!({"a":[big],"b":[0]})).is_err());
    assert!(handle_op("kernel", &json!({"xs":[[0.0]],"hs":[0],"epsilon_e":big})).is_err());
}
#[test]
fn defect_solve_scale_blind_pivot() {
    let r = handle_op(
        "solve_linear",
        &json!({"A":[[1e-200,0.0],[0.0,1e-200]],"b":[1e-200,2e-200]}),
    )
    .unwrap();
    assert_eq!(r["x"], json!([1.0, 2.0]));
}
