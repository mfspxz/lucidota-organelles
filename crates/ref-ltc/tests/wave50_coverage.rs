use ref_ltc::handle_op;
use serde_json::json;
fn weights() -> serde_json::Value {
    json!({"Wx_f":[[0.0]],"WI_f":[[0.0]],"b_f":[0.0],"Wx_tau":[[0.0]],"WI_tau":[[0.0]],"b_tau":[0.0]})
}
#[test]
fn valid_semantics_preserved() {
    let v = handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,"weights":weights()}),
    )
    .unwrap();
    assert!((v["x"][0].as_f64().unwrap() - 0.09803921568627451).abs() < 1e-12);
    // dt<=0 no-op is pre-existing explicit semantics.
    let v = handle_op(
        "step",
        &json!({"x":[0.25],"I":[9.0],"dt":-1.0,"weights":weights()}),
    )
    .unwrap();
    assert_eq!(v["x"][0], 0.25);
    let v = handle_op("evidence_intensity", &json!({"states":[]})).unwrap();
    assert_eq!(v["peak_idx"], -1);
    let v = handle_op("feature_hash", &json!({"text":"hello","dim":4})).unwrap();
    assert_eq!(v["vector"].as_array().unwrap().len(), 4);
}
#[test]
fn unknown_fields_weights_fields_unknown_op() {
    assert!(handle_op(
        "step",
        &json!({"x":[0],"I":[0],"dt":0.1,"weights":weights(),"bogus":1})
    )
    .is_err());
    let mut w = weights();
    w["tau_basee"] = json!(5.0);
    assert!(
        handle_op("step", &json!({"x":[0],"I":[0],"dt":0.1,"weights":w})).is_err(),
        "typo tau_base"
    );
    assert!(handle_op("constants", &json!({"bogus":1})).is_err());
    assert!(handle_op("step", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn tau_epsilon_attractor_validation() {
    for (k, val) in [
        ("tau_base", -1.0),
        ("tau_base", 0.0),
        ("epsilon", -0.5),
        ("epsilon", 0.0),
    ] {
        let mut w = weights();
        w[k] = json!(val);
        assert!(
            handle_op("step", &json!({"x":[0],"I":[0],"dt":0.1,"weights":w})).is_err(),
            "{k}={val}"
        );
    }
    // Both A and scalar attractor: scalar silently ignored even if mistyped.
    let mut w = weights();
    w["A"] = json!([1.0]);
    w["attractor"] = json!("oops");
    assert!(handle_op("step", &json!({"x":[0],"I":[0],"dt":0.1,"weights":w})).is_err());
    let mut w = weights();
    w["weights"] = json!(1);
    assert!(handle_op("step", &json!({"x":[0],"I":[0],"dt":0.1,"weights":"oops"})).is_err());
}
#[test]
fn feature_hash_mistyped_optionals() {
    assert!(handle_op("feature_hash", &json!({"text":"x","dim":"4"})).is_err());
    assert!(handle_op("feature_hash", &json!({"text":"x","dim":4.5})).is_err());
    assert!(handle_op("feature_hash", &json!({"text":"x","seed":7})).is_err());
    let big = "a".repeat(1_000_001);
    assert!(handle_op("feature_hash", &json!({"text":big})).is_err());
}
#[test]
fn sequence_dt_scale_and_bounds() {
    let seq = json!([[0.0, [0.0]], [3600.0, [0.0]]]);
    assert!(handle_op(
        "sequence",
        &json!({"sequence":seq,"weights":weights(),"dt_scale":-1.0})
    )
    .is_err());
    assert!(handle_op(
        "sequence",
        &json!({"sequence":seq,"weights":weights(),"dt_scale":0.0})
    )
    .is_err());
    assert!(handle_op(
        "sequence",
        &json!({"sequence":seq,"weights":weights(),"dt_scale":"x"})
    )
    .is_err());
    let many: Vec<_> = (0..100_001).map(|i| json!([i as f64, [0.0]])).collect();
    assert!(handle_op("sequence", &json!({"sequence":many,"weights":weights()})).is_err());
}
#[test]
fn evidence_ragged_overflow_capped() {
    assert!(
        handle_op("evidence_intensity", &json!({"states":[[1.0,0.0],[1.0]]})).is_err(),
        "ragged zip truncation"
    );
    // Wave81: norm sqrt(2)*1e308 is finite; the old assertion encoded
    // the dot-product overflow defect. Genuine overflow still rejected
    // via a state whose norm exceeds f64 range.
    let v = handle_op("evidence_intensity", &json!({"states":[[1e308,1e308]]})).unwrap();
    assert!(v["peak_norm"].as_f64().unwrap().is_finite());
    assert!(handle_op("evidence_intensity", &json!({"states":[[1.7e308,1.7e308]]})).is_err());
    let many = vec![vec![0.0]; 100_001];
    assert!(handle_op("evidence_intensity", &json!({"states":many})).is_err());
    assert!(
        handle_op("evidence_intensity", &json!({"states":[[]]})).is_err(),
        "vacuous empty state"
    );
}
