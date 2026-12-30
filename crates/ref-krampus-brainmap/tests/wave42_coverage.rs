use ref_krampus_brainmap::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_and_op_rejected() {
    // Typo'd section name was silently dropped from the merge.
    assert!(handle_op("full_features", &json!({"operator": {}, "operater": {}})).is_err());
    assert!(handle_op("master_vector", &json!({"features": {}, "master": {}})).is_err());
    assert!(handle_op("brain_xyz", &json!({"master": {}, "features": {}})).is_err());
    assert!(handle_op("full_features", &json!([])).is_err());
    assert!(handle_op("brain_xyz", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_feature_keys_rejected() {
    // Typo'd feature silently became 0.0 in the master vector / projection.
    assert!(handle_op(
        "master_vector",
        &json!({"features": {"operator_visceral_ratios": 1.0}})
    )
    .is_err());
    assert!(handle_op(
        "master_vector",
        &json!({"features": {"visceral_ratio": 1.0}})
    )
    .is_err());
    assert!(handle_op("brain_xyz", &json!({"master": {"visceral_ratios": 1.0}})).is_err());
    assert!(handle_op(
        "brain_xyz",
        &json!({"master": {"operator_visceral_ratio": 1.0}})
    )
    .is_err());
    // Mistyped values under unknown keys were ignored too.
    assert!(handle_op("brain_xyz", &json!({"master": {"bogus": -5.0}})).is_err());
}

#[test]
fn padded_feature_keys_rejected() {
    assert!(handle_op(
        "full_features",
        &json!({"operator": {" operator_visceral_ratio": 1.0}})
    )
    .is_err());
    assert!(handle_op("full_features", &json!({"operator": {" ": 1.0}})).is_err());
    assert!(handle_op(
        "master_vector",
        &json!({"features": {" operator_visceral_ratio": 1.0}})
    )
    .is_err());
    assert!(handle_op("brain_xyz", &json!({"master": {"visceral_ratio ": 1.0}})).is_err());
}

#[test]
fn caps() {
    let mut section = serde_json::Map::new();
    for i in 0..100_001 {
        section.insert(format!("f{i}"), json!(1.0));
    }
    assert!(handle_op("full_features", &json!({"operator": section})).is_err());
    let text = "a".repeat(1_000_001);
    assert!(handle_op("master_vector", &json!({"features": {}, "text": text})).is_err());
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op(
        "master_vector",
        &json!({"features": {"operator_visceral_ratio": -0.0}}),
    )
    .unwrap();
    assert!(
        out["master"]["visceral_ratio"]
            .as_f64()
            .unwrap()
            .is_sign_positive(),
        "{out}"
    );
    let out = handle_op(
        "brain_xyz",
        &json!({"master": {"visceral_ratio": -0.0, "ledger_density": -0.0}}),
    )
    .unwrap();
    assert!(out["x"].as_f64().unwrap().is_sign_positive(), "{out}");
    let out = handle_op(
        "full_features",
        &json!({"operator": {"operator_visceral_ratio": -0.0}}),
    )
    .unwrap();
    assert!(
        out["features"]["operator_visceral_ratio"]
            .as_f64()
            .unwrap()
            .is_sign_positive(),
        "{out}"
    );
}

#[test]
fn valid_semantics_preserved() {
    // Merge order: later sections override; extra extractor keys pass
    // through full_features; absent features default to 0; blank text -> {}.
    let out = handle_op(
        "full_features",
        &json!({
        "operator": {"operator_visceral_ratio": 1.0, "custom_metric": 2.0},
        "telemetry": {"operator_visceral_ratio": 3.0}}),
    )
    .unwrap();
    assert_eq!(out["features"]["operator_visceral_ratio"], json!(3.0));
    assert_eq!(out["features"]["custom_metric"], json!(2.0));
    let out = handle_op(
        "master_vector",
        &json!({"features": {"operator_visceral_ratio": 0.5}}),
    )
    .unwrap();
    assert_eq!(out["master"]["visceral_ratio"], json!(0.5));
    assert_eq!(out["master"]["tech_ratio"], json!(0.0));
    let out = handle_op("master_vector", &json!({"features": {}, "text": "  "})).unwrap();
    assert_eq!(out["master"], json!({}));
    let out = handle_op("brain_xyz", &json!({"master": {"visceral_ratio": 1.0}})).unwrap();
    assert_eq!(out["x"], json!(8.0));
    assert_eq!(out["y"], json!(0.0));
}
