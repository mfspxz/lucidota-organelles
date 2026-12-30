use ref_ssim_vfe::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_and_passthrough_preserved() {
    let v = handle_op("ssim", &json!({"x":[0,10],"y":[0,10]})).unwrap();
    assert_eq!(v["ssim"], 1.0);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[0],"sigma_q":[1],"mu_p":[0],"sigma_p":[1]}),
    )
    .unwrap();
    assert_eq!(v["kl"], 0.0);
    // Route extras are passthrough; packet extras are caller context.
    let v = handle_op(
        "hybrid",
        &json!({"packet":{"text":"hi","ctx":1},
        "route":{"text":"hi","custom":"keep"}}),
    )
    .unwrap();
    assert_eq!(v["custom"], "keep");
    assert_eq!(v["similarity"], 1.0);
    let v = handle_op(
        "evaluate",
        &json!({"packet":{"text":"hi"},"route":{"text":"hi"}}),
    )
    .unwrap();
    assert_eq!(v["similarity"], 1.0);
}
#[test]
fn unknown_fields_typos_nonobject_and_unknown_op() {
    assert!(handle_op("ssim", &json!({"x":[1],"y":[1],"bogus":1})).is_err());
    // Typo'd eta silently fell back to default 0.1.
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[2],"A":[[1]],
        "sigma_obs":[1],"etaa":5})
    )
    .is_err());
    assert!(handle_op("ssim", &json!([1])).is_err(), "non-object");
    assert_eq!(
        handle_op("ssimm", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn unbounded_inputs_capped() {
    let big = vec![1.0; 100_001];
    assert!(handle_op("ssim", &json!({"x":big,"y":big})).is_err());
    let a = vec![vec![0.0; 400]; 400];
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":vec![0.0;400],
        "obs":vec![0.0;400],"A":a,"sigma_obs":vec![1.0;400]})
    )
    .is_err());
    let text = "a".repeat(1_000_001);
    assert!(handle_op(
        "hybrid",
        &json!({"packet":{"text":text},
        "route":{"text":text}})
    )
    .is_err());
}
#[test]
fn vacuous_and_invalid_ssim_params_rejected() {
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[],"sigma_q":[],"mu_p":[],"sigma_p":[]})
    )
    .is_err());
    assert!(handle_op(
        "free_energy",
        &json!({"mu_q":[],"sigma_q":[],"mu_p":[],
        "sigma_p":[],"obs":[],"sigma_obs":[]})
    )
    .is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":[],"obs":[],"A":[],"sigma_obs":[]})
    )
    .is_err());
    // dynamic_range 0 with zero samples gave 0/0 = NaN -> JSON null.
    assert!(handle_op("ssim", &json!({"x":[0],"y":[0],"dynamic_range":0})).is_err());
    assert!(handle_op("ssim", &json!({"x":[1],"y":[1],"dynamic_range":-255})).is_err());
    assert!(handle_op("ssim", &json!({"x":[1],"y":[1],"k1":-0.01})).is_err());
}
#[test]
fn overflow_not_null_and_negative_zero_normalized() {
    assert!(handle_op("ssim", &json!({"x":[1e308,1e308],"y":[1e308,1e308]})).is_err());
    // Wave79: sigma^2 overflow/underflow had finite KL (~1417.5,
    // scaled fallback); genuine free_energy overflow below retained.
    let v = handle_op(
        "kl",
        &json!({"mu_q":[0],"sigma_q":[1e-308],
        "mu_p":[0],"sigma_p":[1e308]}),
    )
    .unwrap();
    assert!(v["kl"].as_f64().unwrap().is_finite());
    assert!(handle_op(
        "free_energy",
        &json!({"mu_q":[0],"sigma_q":[1],"mu_p":[0],
        "sigma_p":[1],"obs":[1e308],"sigma_obs":[1e-308]})
    )
    .is_err());
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[-0.0],"obs":[-0.0],
        "A":[[1]],"sigma_obs":[1]}),
    )
    .unwrap();
    assert_eq!(v["mu_q_new"][0].as_f64().unwrap().signum(), 1.0);
}
#[test]
fn hybrid_mistyped_text_fields_not_silently_ignored() {
    // Non-object packet silently became empty input text.
    assert!(handle_op("hybrid", &json!({"packet":"hi","route":{"text":"hi"}})).is_err());
    assert!(handle_op("hybrid", &json!({"packet":{"text":"hi"},"route":"hi"})).is_err());
    // Mistyped text_surface silently fell through to text.
    assert!(handle_op(
        "hybrid",
        &json!({"packet":{"text_surface":123,"text":"hi"},
        "route":{"text":"hi"}})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"packet":{"text":"hi"},
        "route":{"text":123,"raw_command":"hi"}})
    )
    .is_err());
}
