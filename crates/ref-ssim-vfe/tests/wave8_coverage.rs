use ref_ssim_vfe::handle_op;
use serde_json::json;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn ssim_exact_and_errors() {
    let v = handle_op("ssim", &json!({"x":[0,10,20,30],"y":[0,10,20,30]})).unwrap();
    close(v["ssim"].as_f64().unwrap(), 1.0);
    let v = handle_op("ssim", &json!({"x":[0,10,20,30],"y":[0,10,20,40]})).unwrap();
    close(v["ssim"].as_f64().unwrap(), 0.9423090815822134);
    let v = handle_op("ssim", &json!({"x":[1,2,3],"y":[3,2,1]})).unwrap();
    close(v["ssim"].as_f64().unwrap(), 0.9554485082211424);
    assert!(handle_op("ssim", &json!({"x":[],"y":[]})).is_err());
    assert!(handle_op("ssim", &json!({"x":[1],"y":[1,2]})).is_err());
}

#[test]
fn kl_exact_and_mismatch_rejected() {
    let v = handle_op(
        "kl",
        &json!({"mu_q":[0],"sigma_q":[1],
        "mu_p":[0],"sigma_p":[1]}),
    )
    .unwrap();
    close(v["kl"].as_f64().unwrap(), 0.0);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[1],"sigma_q":[2],
        "mu_p":[0],"sigma_p":[1]}),
    )
    .unwrap();
    close(v["kl"].as_f64().unwrap(), 1.3068528194400546);
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[0],"sigma_q":[0],
        "mu_p":[0],"sigma_p":[1]})
    )
    .is_err());
    // Defect: length mismatch indexed sigma_p[i] and panicked.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[0,0],"sigma_q":[1,1],
        "mu_p":[0],"sigma_p":[1]})
    )
    .is_err());
}

#[test]
fn free_energy_exact_and_mismatch_rejected() {
    let v = handle_op(
        "free_energy",
        &json!({"mu_q":[0],"sigma_q":[1],
        "mu_p":[0],"sigma_p":[1],"obs":[1],"sigma_obs":[1]}),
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
        &json!({"mu_q":[0],"sigma_q":[1],
        "mu_p":[0],"sigma_p":[1],"obs":[1],"sigma_obs":[0]})
    )
    .is_err());
    assert!(handle_op(
        "free_energy",
        &json!({"mu_q":[0],"sigma_q":[1],
        "mu_p":[0],"sigma_p":[1],"obs":[1,2],"sigma_obs":[1,1]})
    )
    .is_err());
}

#[test]
fn belief_update_exact_and_sigma_validated() {
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],
        "A":[[1,0],[0,1]],"sigma_obs":[1,2],"eta":0.1}),
    )
    .unwrap();
    close(v["mu_q_new"][0].as_f64().unwrap(), 0.2);
    close(v["mu_q_new"][1].as_f64().unwrap(), 0.1);
    // Defect: sigma_obs=0 divided by zero, emitting inf/null instead of Err
    // (free_energy checked this; belief_update did not).
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[2],
        "A":[[1]],"sigma_obs":[0],"eta":0.1})
    )
    .is_err());
    // Ragged A panicked on row[j].
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],
        "A":[[1,0],[0]],"sigma_obs":[1,2],"eta":0.1})
    )
    .is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[2,4],
        "A":[[1],[0]],"sigma_obs":[1],"eta":0.1})
    )
    .is_err());
}

#[test]
fn hybrid_identical_text_exact() {
    let v = handle_op(
        "hybrid",
        &json!({"packet":{"text":"ab"},
        "route":{"text":"ab"}}),
    )
    .unwrap();
    close(v["similarity"].as_f64().unwrap(), 1.0);
    close(v["free_energy"].as_f64().unwrap(), 72.88702613646889);
    assert_eq!(v["engine_channel"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(v["outbound_state"], json!("draft_only"));
    assert_eq!(v["_vec_input"], json!([97.0, 98.0]));
    assert_eq!(v["_vec_output"], json!([97.0, 98.0]));
}

#[test]
fn evaluate_refine_and_errors() {
    let input = json!({"packet":{"text":"ab"},"route":{"text":"ab"}});
    let v = handle_op("evaluate", &input).unwrap();
    close(v["similarity"].as_f64().unwrap(), 1.0);
    close(
        v["free_energy_initial"].as_f64().unwrap(),
        72.88702613646889,
    );
    close(
        v["free_energy_refined"].as_f64().unwrap(),
        72.88702613646889,
    );
    let v = handle_op("refine", &input).unwrap();
    assert_eq!(v["refined_output_vector"], json!([97.0, 98.0]));
    close(v["belief_update_step"].as_f64().unwrap(), 0.05);
    // Both texts empty: SSIM over empty samples is rejected, not NaN.
    assert!(handle_op("hybrid", &json!({"packet":{},"route":{}})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
