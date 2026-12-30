use ref_ssim_vfe::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent dynamic_range/k1/k2/eta defaults; route passthrough kept.
    let v = handle_op("ssim", &json!({"x":[0,10],"y":[0,10]})).unwrap();
    assert_eq!(v["ssim"], json!(1.0));
    let v = handle_op(
        "hybrid",
        &json!({"packet":{"text":"hi"},"route":{"text":"hi","tag":"keep"}}),
    )
    .unwrap();
    assert_eq!(v["tag"], json!("keep"));
    // Pinned: ssim overflow at 1e308 identical samples stays rejected.
    assert!(handle_op("ssim", &json!({"x":[1e308,1e308],"y":[1e308,1e308]})).is_err());
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "ssim" => &["x", "y", "dynamic_range", "k1", "k2"],
            "kl" => &["mu_q", "sigma_q", "mu_p", "sigma_p"],
            "free_energy" => &["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],
            "belief_update" => &["mu_q", "obs", "A", "sigma_obs", "eta"],
            "hybrid" => &["packet", "route"],
            "refine" | "evaluate" => &["packet", "route", "eta"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo79() {
    let big = 9007199254740993u64;
    assert!(handle_op("ssim", &json!({"x":[big],"y":[1]})).is_err());
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[big],"sigma_q":[1],"mu_p":[0],"sigma_p":[1]})
    )
    .is_err());
    assert!(handle_op("ssim", &json!({"x":[1],"y":[1],"k1":big})).is_err());
    let mut i = json!({"x":[1],"y":[1]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("ssim", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order79() {
    // Mistyped k1 masked by malformed x (required parsed first).
    let e = handle_op("ssim", &json!({"x":"bad","y":[1],"k1":"bad"})).unwrap_err();
    assert!(e.message.contains("k1"), "{}", e.message);
    // Mistyped eta masked by malformed A in belief_update.
    let e = handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[1],"A":"bad","sigma_obs":[1],"eta":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta"), "{}", e.message);
    // Route passthrough unbounded: cloned and echoed without a budget.
    let route = json!({"text":"hi","blob":"a".repeat(2_000_000)});
    assert!(handle_op("hybrid", &json!({"packet":{"text":"hi"},"route":route})).is_err());
}
#[test]
fn overflow_fallback79() {
    // sigma^2 overflowed although KL is finite: equal huge sigmas -> 0;
    // mu diff 1e308 at sigma_p 1e308 -> 0.5.
    let v = handle_op(
        "kl",
        &json!({"mu_q":[0],"sigma_q":[1e308],"mu_p":[0],"sigma_p":[1e308]}),
    )
    .unwrap();
    assert_eq!(v["kl"], json!(0.0));
    let v = handle_op(
        "kl",
        &json!({"mu_q":[1e308],"sigma_q":[1e308],"mu_p":[0],"sigma_p":[1e308]}),
    )
    .unwrap();
    assert!((v["kl"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    // ln(2*pi*sigma_obs^2) overflowed/underflowed although finite.
    for so in [1e308, 1e-308] {
        let v = handle_op(
            "free_energy",
            &json!({"mu_q":[0],"sigma_q":[1],"mu_p":[0],"sigma_p":[1],"obs":[0],"sigma_obs":[so]}),
        )
        .unwrap();
        assert!(v["free_energy"].as_f64().unwrap().is_finite(), "{so}");
    }
    // Genuine overflow still rejected: KL at sigma_p=1, mu diff 1e308.
    assert!(handle_op(
        "kl",
        &json!({"mu_q":[1e308],"sigma_q":[1],"mu_p":[0],"sigma_p":[1]})
    )
    .is_err());
}
#[test]
fn guard_property79() {
    // SSIM(x,x)=1; KL >= 0 and zero iff equal.
    let v = handle_op("ssim", &json!({"x":[1,2,3],"y":[1,2,3]})).unwrap();
    assert!((v["ssim"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[1],"sigma_q":[2],"mu_p":[0],"sigma_p":[1]}),
    )
    .unwrap();
    assert!(v["kl"].as_f64().unwrap() > 0.0);
    let v = handle_op(
        "kl",
        &json!({"mu_q":[1],"sigma_q":[2],"mu_p":[1],"sigma_p":[2]}),
    )
    .unwrap();
    assert_eq!(v["kl"], json!(0.0));
}
