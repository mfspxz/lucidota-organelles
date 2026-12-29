use ref_krampus_brainmap::handle_op;
use serde_json::json;
#[test]
fn full_features_merge_order() {
    let o = handle_op(
        "full_features",
        &json!({"operator":{"a":1,"b":1},"psyche":{"b":2},"telemetry":{"c":3}}),
    )
    .unwrap();
    assert_eq!(o["features"], json!({"a":1,"b":2,"c":3}));
}
#[test]
fn master_vector_exact() {
    let o = handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":0.5,"telemetry_manic_velocity":2.5}}),
    )
    .unwrap();
    assert_eq!(o["master"]["visceral_ratio"], json!(0.5));
    assert_eq!(o["master"]["manic_velocity"], json!(2.5));
    assert_eq!(o["master"]["tech_ratio"], json!(0.0));
    assert_eq!(o["master"].as_object().unwrap().len(), 24);
    let o = handle_op("master_vector", &json!({"text":"  "})).unwrap();
    assert_eq!(o["master"], json!({}));
}
#[test]
fn brain_xyz_exact() {
    let o = handle_op(
        "brain_xyz",
        &json!({"master":{
        "visceral_ratio":0.5,"ledger_density":0.5,"directive_ratio":8,"recursion_score":0.25,
        "forensic_shield_ratio":0.5,"poetic_entropy":0.5,"dissociative_index":8,
        "resource_exhaustion_metric":0.5,"bureaucratic_weaponization_index":0.25,
        "corporate_grit_tension":0.5,"countdown_density":0.5,"asset_structuring_weight":0.5,
        "swarm_orchestration_density":0.5,"chaotic_good_tax":0.5,"agent_symmetry_ratio":2,
        "protocol_discipline":5,"manic_velocity":2.5}}),
    )
    .unwrap();
    assert_eq!(o, json!({"x":9.0,"y":10.0,"z":15.0}));
}
#[test]
fn brain_xyz_sparse_and_clamp() {
    let o = handle_op("brain_xyz", &json!({"master":{"directive_ratio":16}})).unwrap();
    assert_eq!(o, json!({"x":1.0,"y":0.0,"z":0.0}));
}
#[test]
fn full_and_master_malformed_rejected() {
    assert!(handle_op("full_features", &json!({})).is_err());
    assert!(handle_op("full_features", &json!({"operator":[1]})).is_err());
    assert!(handle_op("full_features", &json!({"operator":{"a":"x"}})).is_err());
    assert!(handle_op("full_features", &json!({"operator":{"a":-1}})).is_err());
    assert!(handle_op("master_vector", &json!({})).is_err());
    assert!(handle_op("master_vector", &json!({"features":[]})).is_err());
    assert!(handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":"x"}})
    )
    .is_err());
    assert!(handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":-1}})
    )
    .is_err());
    assert!(handle_op("master_vector", &json!({"text":7,"features":{}})).is_err());
}
#[test]
fn brain_xyz_malformed_rejected() {
    assert!(handle_op("brain_xyz", &json!({})).is_err());
    assert!(handle_op("brain_xyz", &json!({"master":[]})).is_err());
    assert!(handle_op("brain_xyz", &json!({"master":{"visceral_ratio":"x"}})).is_err());
    assert!(handle_op("brain_xyz", &json!({"master":{"visceral_ratio":-1}})).is_err());
    assert!(handle_op("brain_xyz", &json!({"master":{"visceral_ratio":1e308}})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
