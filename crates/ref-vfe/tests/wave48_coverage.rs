use ref_vfe::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op(
        "kl",
        &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1,"bogus":1})
    )
    .is_err());
    // Typo'd eta silently fell back to default 0.1.
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,"A":[[1]],"sigma_obs":1,"etaa":5})
    )
    .is_err());
    assert!(handle_op("kl", &json!([0])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_broadcast_mismatch() {
    assert_eq!(handle_op("kll", &json!({})).unwrap_err().code, "not_found");
    // Lengths neither 1 nor n silently repeat-last broadcast.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[0,1],"sigma_q":[1,1,1],"mu_p":0,"sigma_p":1})
    )
    .is_err());
    // sigma_obs length 2 for obs length 3 silently repeated last.
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0,0,0],"obs":[1,2,3],
                "A":[[1,0,0],[0,1,0],[0,0,1]],"sigma_obs":[1,2]})
    )
    .is_err());
    // obs_plus length 2 for obs length 3 silently repeat-last expanded.
    assert!(handle_op(
        "active_inference",
        &json!({"mu_q":[0,0,0],"sigma_q":1,"obs":[1,2,3],
                "A":[[1,0,0],[0,1,0],[0,0,1]],"sigma_obs":1,
                "obs_plus":[1,2],"obs_minus":0})
    )
    .is_err());
}
#[test]
fn vacuous_empty_inputs_rejected() {
    assert!(handle_op(
        "precision_weighted",
        &json!({"predictions":[],"obs_list":[],"precisions":[]})
    )
    .is_err());
    assert!(handle_op(
        "precision_weighted",
        &json!({"predictions":[[]],"obs_list":[[]],"precisions":[1]})
    )
    .is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[],"obs":[],"A":[],"sigma_obs":1})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let big = vec![0.0; 100_001];
    assert!(handle_op("kl", &json!({"mu_q":big,"sigma_q":1,"mu_p":0,"sigma_p":1})).is_err());
    // Matrix elements > 100k.
    let a = vec![vec![0.0; 400]; 400];
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":vec![0.0;400],"obs":vec![0.0;400],"A":a,"sigma_obs":1})
    )
    .is_err());
    let preds = vec![vec![0.0; 400]; 400];
    assert!(handle_op(
        "precision_weighted",
        &json!({"predictions":preds,"obs_list":vec![vec![0.0;400];400],
                "precisions":vec![1.0;400]})
    )
    .is_err());
}
#[test]
fn overflow_rejected_not_null() {
    // (mu_q-mu_p) overflows -> inf -> JSON null.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":1e308,"sigma_q":1,"mu_p":-1e308,"sigma_p":1})
    )
    .is_err());
    assert!(handle_op(
        "free_energy",
        &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1,
                "obs":1e308,"sigma_obs":1e-308})
    )
    .is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":1e308,"A":[[1e308]],"sigma_obs":1,"eta":1})
    )
    .is_err());
    assert!(handle_op(
        "precision_weighted",
        &json!({"predictions":[[0]],"obs_list":[[1e308]],"precisions":[1e308]})
    )
    .is_err());
}
#[test]
fn neg_zero_and_valid_semantics_preserved() {
    // 0 * negative error was -0.0.
    let out = handle_op(
        "precision_weighted",
        &json!({"predictions":[[1]],"obs_list":[[0]],"precisions":[0]}),
    )
    .unwrap();
    assert_eq!(out["errors"].to_string(), "[[0.0]]");
    // Scalar broadcast + absent eta default preserved.
    let out = handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],"A":[[1,0],[0,1]],"sigma_obs":1}),
    )
    .unwrap();
    assert_eq!(out["mu_q_new"], json!([0.2, 0.4]));
    // sigma_obs scalar broadcast preserved (length-1 rule).
    let out = handle_op(
        "kl",
        &json!({"mu_q":[0,0],"sigma_q":1,"mu_p":0,"sigma_p":1}),
    )
    .unwrap();
    assert_eq!(out["kl"], json!(0.0));
}
