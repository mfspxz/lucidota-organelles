use ref_vfe::handle_op;
use serde_json::json;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn kl_scalar_broadcast_and_vector_exact() {
    let v = handle_op(
        "kl",
        &json!({"mu_q":1,"sigma_q":2,
        "mu_p":0,"sigma_p":1}),
    )
    .unwrap();
    close(v["kl"].as_f64().unwrap(), 1.3068528194400546);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[0,1],"sigma_q":[1,2],
        "mu_p":[0,0],"sigma_p":[1,1]}),
    )
    .unwrap();
    close(v["kl"].as_f64().unwrap(), 1.3068528194400546);
    assert!(handle_op(
        "kl",
        &json!({"mu_q":0,"sigma_q":0,
        "mu_p":0,"sigma_p":1})
    )
    .is_err());
}

#[test]
fn free_energy_exact() {
    let v = handle_op(
        "free_energy",
        &json!({"mu_q":0,"sigma_q":1,
        "mu_p":0,"sigma_p":1,"obs":1,"sigma_obs":1}),
    )
    .unwrap();
    close(v["free_energy"].as_f64().unwrap(), 1.4189385332046727);
    let v = handle_op(
        "free_energy",
        &json!({"mu_q":[1,2],"sigma_q":[1,1],
        "mu_p":[0,0],"sigma_p":[2,2],"obs":[1,3],"sigma_obs":[1,2]}),
    )
    .unwrap();
    close(v["free_energy"].as_f64().unwrap(), 3.9173186080891815);
    assert!(handle_op(
        "free_energy",
        &json!({"mu_q":0,"sigma_q":1,
        "mu_p":0,"sigma_p":1,"obs":1,"sigma_obs":0})
    )
    .is_err());
}

#[test]
fn belief_update_scalar_and_vector_exact() {
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,
        "A":[[1]],"sigma_obs":1,"eta":0.1}),
    )
    .unwrap();
    close(v["mu_q_new"].as_f64().unwrap(), 0.2);
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],
        "A":[[1,0],[0,1]],"sigma_obs":[1,2],"eta":0.1}),
    )
    .unwrap();
    close(v["mu_q_new"][0].as_f64().unwrap(), 0.2);
    close(v["mu_q_new"][1].as_f64().unwrap(), 0.1);
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,
        "A":[[1]],"sigma_obs":0,"eta":0.1})
    )
    .is_err());
}

#[test]
fn precision_weighted_exact_and_errors() {
    let v = handle_op(
        "precision_weighted",
        &json!({
        "predictions":[[1,2],[0,0]],"obs_list":[[3,2],[1,-1]],
        "precisions":[2,0.5]}),
    )
    .unwrap();
    assert_eq!(v["errors"], json!([[4.0, 0.0], [0.5, -0.5]]));
    assert!(handle_op(
        "precision_weighted",
        &json!({
        "predictions":[[1]],"obs_list":[[3]],"precisions":[-1]})
    )
    .is_err());
    assert!(handle_op(
        "precision_weighted",
        &json!({
        "predictions":[[1],[0]],"obs_list":[[3]],"precisions":[1,1]})
    )
    .is_err());
}

#[test]
fn active_inference_exact() {
    // sigma_p = 10*sigma_q; mu_new = 0.1; f_plus-f_minus = 1.8 over 2*eps.
    let v = handle_op(
        "active_inference",
        &json!({"mu_q":0,"sigma_q":1,
        "obs":1,"A":[[1]],"sigma_obs":1,"obs_plus":2,"obs_minus":0}),
    )
    .unwrap();
    close(v["mu_q_new"][0].as_f64().unwrap(), 0.1);
    close(v["action"].as_f64().unwrap(), -45.0);
    close(v["free_energy"].as_f64().unwrap(), 3.2265236261987185);
}

#[test]
fn malformed_rejected_not_panic() {
    // Defect: broadcast of an empty array underflowed c.len()-1.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[],"sigma_q":1,
        "mu_p":0,"sigma_p":1})
    )
    .is_err());
    assert!(handle_op(
        "active_inference",
        &json!({"mu_q":0,"sigma_q":1,
        "obs":1,"A":[[1]],"sigma_obs":1,"obs_plus":[],"obs_minus":0})
    )
    .is_err());
    // Ragged A panicked on row[j]; empty sigma_obs underflowed len-1.
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],
        "A":[[1,0],[0]],"sigma_obs":[1,2],"eta":0.1})
    )
    .is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,
        "A":[[1]],"sigma_obs":[],"eta":0.1})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
