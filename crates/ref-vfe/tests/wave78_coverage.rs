use ref_vfe::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved78() {
    // Scalar broadcast, absent eta/eta_belief/eta_action defaults.
    let out = handle_op(
        "belief_update",
        &json!({"mu_q":[0,0],"obs":[2,4],"A":[[1,0],[0,1]],"sigma_obs":1}),
    )
    .unwrap();
    assert_eq!(out["mu_q_new"], json!([0.2, 0.4]));
    let out = handle_op(
        "active_inference",
        &json!({"mu_q":0,"sigma_q":1,"obs":1,"A":[[1]],"sigma_obs":1,
                "obs_plus":2,"obs_minus":0}),
    )
    .unwrap();
    assert!((out["action"].as_f64().unwrap() + 45.0).abs() < 1e-12);
    let out = handle_op("kl", &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1})).unwrap();
    assert_eq!(out["kl"], json!(0.0));
}
#[test]
fn manifest_schemas_closed78() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("kl", vec!["mu_q", "sigma_q", "mu_p", "sigma_p"]),
        (
            "free_energy",
            vec!["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],
        ),
        (
            "belief_update",
            vec!["mu_q", "obs", "A", "sigma_obs", "eta"],
        ),
        (
            "active_inference",
            vec![
                "mu_q",
                "sigma_q",
                "obs",
                "A",
                "sigma_obs",
                "obs_plus",
                "obs_minus",
                "eta_belief",
                "eta_action",
            ],
        ),
        (
            "precision_weighted",
            vec!["predictions", "obs_list", "precisions"],
        ),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo78() {
    // Integers beyond 2^53 rounded through as_f64.
    let big = 9007199254740993u64;
    assert!(handle_op("kl", &json!({"mu_q":big,"sigma_q":1,"mu_p":0,"sigma_p":1})).is_err());
    assert!(handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,"A":[[big]],"sigma_obs":1})
    )
    .is_err());
    assert!(handle_op(
        "precision_weighted",
        &json!({"predictions":[[0]],"obs_list":[[1]],"precisions":[big]})
    )
    .is_err());
    let mut i = json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("kl", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order78() {
    // Mistyped eta masked by malformed A / shape errors.
    let e = handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,"A":"x","sigma_obs":1,"eta":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta"), "{}", e.message);
    // Mistyped eta_action masked by malformed required fields.
    let e = handle_op(
        "active_inference",
        &json!({"mu_q":"x","sigma_q":1,"obs":1,"A":[[1]],"sigma_obs":1,
                "obs_plus":2,"obs_minus":0,"eta_action":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta_action"), "{}", e.message);
    // Matrix element cap masked by a mistyped element (conversion first):
    // 400x400 = 160000 elements, first element mistyped.
    let mut a: Vec<Vec<serde_json::Value>> = vec![vec![json!(0.0); 400]; 400];
    a[0][0] = json!("x");
    let e = handle_op(
        "belief_update",
        &json!({"mu_q":vec![0.0;400],"obs":vec![0.0;400],"A":a,"sigma_obs":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("matrix exceeds"), "{}", e.message);
}
#[test]
fn overflow_fallback78() {
    // sigma^2 overflowed although KL is finite: equal huge sigmas -> 0;
    // mu diff 1e308 at sigma_p 1e308 -> 0.5.
    let out = handle_op(
        "kl",
        &json!({"mu_q":0,"sigma_q":1e308,"mu_p":0,"sigma_p":1e308}),
    )
    .unwrap();
    assert!(out["kl"].as_f64().unwrap().abs() < 1e-12, "{}", out["kl"]);
    let out = handle_op(
        "kl",
        &json!({"mu_q":1e308,"sigma_q":1e308,"mu_p":0,"sigma_p":1e308}),
    )
    .unwrap();
    assert!(
        (out["kl"].as_f64().unwrap() - 0.5).abs() < 1e-12,
        "{}",
        out["kl"]
    );
    // ln(2*pi*sigma_obs^2) overflowed/underflowed although the
    // reconstruction term is finite at both extremes.
    let out = handle_op(
        "free_energy",
        &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1,"obs":0,"sigma_obs":1e308}),
    )
    .unwrap();
    let want = 0.5 * (2.0 * std::f64::consts::PI).ln() + 1e308f64.ln();
    assert!(
        (out["free_energy"].as_f64().unwrap() - want).abs() < 1e-9,
        "{} vs {want}",
        out["free_energy"]
    );
    let out = handle_op(
        "free_energy",
        &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1,"obs":0,"sigma_obs":1e-308}),
    )
    .unwrap();
    let want = 0.5 * (2.0 * std::f64::consts::PI).ln() + 1e-308f64.ln();
    assert!(
        (out["free_energy"].as_f64().unwrap() - want).abs() < 1e-9,
        "{} vs {want}",
        out["free_energy"]
    );
    // Genuine overflow still rejected.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":1e308,"sigma_q":1,"mu_p":-1e308,"sigma_p":1})
    )
    .is_err());
}
#[test]
fn guard_property78() {
    // KL >= 0 and zero iff equal; free_energy >= KL component here.
    for (mq, sq) in [(0.0, 1.0), (1.0, 2.0), (-3.0, 0.5)] {
        let out = handle_op("kl", &json!({"mu_q":mq,"sigma_q":sq,"mu_p":0,"sigma_p":1})).unwrap();
        assert!(out["kl"].as_f64().unwrap() >= 0.0);
    }
}
