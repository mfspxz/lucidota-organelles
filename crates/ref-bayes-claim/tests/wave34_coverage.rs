use ref_bayes_claim::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn upd(extra: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let mut base = json!({"id": "c", "posterior": 0.5,
                          "evidence_id": "ev-1", "likelihood_ratio": 3});
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    handle_op("update", &base)
}
#[test]
fn exact_valid_preserved() {
    let out = upd(json!({})).unwrap();
    approx(out["posterior"].as_f64().unwrap(), 0.75);
    assert_eq!(out["evidence_ids"], json!(["ev-1"]));
    let out = upd(json!({"evidence_ids": ["ev-0"]})).unwrap();
    assert_eq!(out["evidence_ids"], json!(["ev-0", "ev-1"]));
}
#[test]
fn unknown_field_and_unknown_op() {
    assert!(upd(json!({"likelihood_ratios": 3})).is_err());
    assert!(handle_op("update", &json!(["c", 0.5])).is_err());
    // Unknown op was "rejected", unlike the uniform not_found elsewhere.
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
    // llr is a known op: still rejected, not not_found.
    assert_eq!(
        handle_op("llr", &json!({"claim_id": "c"}))
            .unwrap_err()
            .code,
        "rejected"
    );
}
#[test]
fn evidence_ids_bounded() {
    // Unbounded list with an O(n^2) duplicate scan.
    let ids: Vec<String> = (0..100_001).map(|i| format!("ev-{i}")).collect();
    assert!(upd(json!({"evidence_ids": ids, "evidence_id": "ev-new"})).is_err());
}
#[test]
fn negative_zero_prior_normalized() {
    let out = handle_op(
        "update",
        &json!({"id": "c", "posterior": -0.0,
                "evidence_id": "e", "likelihood_ratio": 3}),
    )
    .unwrap();
    assert!(out["prior"].as_f64().unwrap().is_sign_positive(), "{out}");
    assert!(
        out["posterior"].as_f64().unwrap().is_sign_positive(),
        "{out}"
    );
}
#[test]
fn many_evidence_ids_exact_order() {
    let ids: Vec<String> = (0..1000).map(|i| format!("ev-{i}")).collect();
    let out = upd(json!({"evidence_ids": ids, "evidence_id": "ev-1000"})).unwrap();
    assert_eq!(out["evidence_ids"].as_array().unwrap().len(), 1001);
    assert_eq!(out["evidence_ids"][1000], json!("ev-1000"));
    approx(out["posterior"].as_f64().unwrap(), 0.75);
    // Duplicate deep in the list still rejected.
    let mut ids: Vec<String> = (0..1000).map(|i| format!("ev-{i}")).collect();
    ids.push("ev-0".to_string());
    assert!(upd(json!({"evidence_ids": ids, "evidence_id": "ev-new"})).is_err());
}
#[test]
fn boundaries_and_rejects_preserved() {
    approx(
        upd(json!({"posterior": 0.0, "likelihood_ratio": 100})).unwrap()["posterior"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        upd(json!({"posterior": 1e-308, "likelihood_ratio": 1e308})).unwrap()["posterior"]
            .as_f64()
            .unwrap(),
        0.5,
    );
    assert!(upd(json!({"likelihood_ratio": -1})).is_err());
    assert!(upd(json!({"evidence_ids": ["ev-1"]})).is_err());
}
