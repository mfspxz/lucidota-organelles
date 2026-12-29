use ref_bayes_claim::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn upd(post: f64, lr: f64) -> serde_json::Value {
    handle_op(
        "update",
        &json!({"id": "claim-1", "posterior": post,
                "evidence_id": "ev-1", "likelihood_ratio": lr}),
    )
    .unwrap()
}

#[test]
fn update_exact_odds_form() {
    let out = upd(0.5, 3.0);
    approx(out["posterior"].as_f64().unwrap(), 0.75);
    approx(out["prior"].as_f64().unwrap(), 0.5);
    assert_eq!(out["id"], json!("claim-1"));
    assert_eq!(out["evidence_ids"], json!(["ev-1"]));
    approx(upd(0.25, 3.0)["posterior"].as_f64().unwrap(), 0.5);
    approx(upd(0.3, 1.0)["posterior"].as_f64().unwrap(), 0.3);
    approx(upd(0.5, 1.0 / 3.0)["posterior"].as_f64().unwrap(), 0.25);
}

#[test]
fn boundaries_exact() {
    approx(upd(0.0, 100.0)["posterior"].as_f64().unwrap(), 0.0);
    approx(upd(1.0, 0.01)["posterior"].as_f64().unwrap(), 1.0);
    approx(upd(0.5, 0.0)["posterior"].as_f64().unwrap(), 0.0);
    approx(upd(0.0, 0.0)["posterior"].as_f64().unwrap(), 0.0);
}

#[test]
fn huge_lr_stable_not_null() {
    // Odds overflow to inf/inf = NaN -> JSON null in the unscaled form.
    let out = upd(0.999999, 1e308);
    approx(out["posterior"].as_f64().unwrap(), 1.0);
    let mid = handle_op(
        "update",
        &json!({"id": "c", "posterior": 1e-308,
                "evidence_id": "e", "likelihood_ratio": 1e308}),
    )
    .unwrap();
    approx(mid["posterior"].as_f64().unwrap(), 0.5);
}

#[test]
fn malformed_posterior_and_lr_rejected() {
    // Clamping 2.0 -> 1.0 / -1.0 -> 0.0 silently invents a probability.
    for (post, lr) in [(-0.1, 3.0), (1.1, 3.0), (2.0, 3.0), (0.5, -1.0)] {
        assert!(
            handle_op(
                "update",
                &json!({"id": "c", "posterior": post,
                        "evidence_id": "e", "likelihood_ratio": lr})
            )
            .is_err(),
            "post={post} lr={lr}"
        );
    }
    assert!(handle_op(
        "update",
        &json!({"id": "c", "posterior": "0.5", "evidence_id": "e", "likelihood_ratio": 3})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"id": "c", "posterior": 0.5, "evidence_id": "e"})
    )
    .is_err());
}

#[test]
fn evidence_malformed_rejected() {
    let base = |ids: serde_json::Value, ev: &str| {
        json!({"id": "c", "posterior": 0.5, "evidence_ids": ids,
               "evidence_id": ev, "likelihood_ratio": 3})
    };
    // Mistyped evidence_ids silently became [] and lost prior evidence.
    assert!(handle_op("update", &base(json!("ev-0"), "ev-1")).is_err());
    assert!(handle_op("update", &base(json!({"ev-0": true}), "ev-1")).is_err());
    assert!(handle_op("update", &base(json!([1]), "ev-1")).is_err());
    assert!(handle_op("update", &base(json!([""]), "ev-1")).is_err());
    assert!(handle_op("update", &base(json!(["ev-0", "ev-0"]), "ev-1")).is_err());
    // Re-appending the same evidence double-counts it.
    assert!(handle_op("update", &base(json!(["ev-1"]), "ev-1")).is_err());
    assert!(handle_op("update", &base(json!([]), " ")).is_err());
    assert!(handle_op(
        "update",
        &json!({"id": " ", "posterior": 0.5, "evidence_id": "e", "likelihood_ratio": 3})
    )
    .is_err());
    let ok = handle_op("update", &base(json!(["ev-0"]), "ev-1")).unwrap();
    assert_eq!(ok["evidence_ids"], json!(["ev-0", "ev-1"]));
}

#[test]
fn llr_and_unknown_rejected() {
    assert!(handle_op("llr", &json!({"claim_id": "c"})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}
