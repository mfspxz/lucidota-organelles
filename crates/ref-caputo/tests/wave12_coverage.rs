use ref_caputo::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn gamma_exact() {
    approx(
        handle_op("gamma", &json!({"z":1})).unwrap()["gamma"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        handle_op("gamma", &json!({"z":5})).unwrap()["gamma"]
            .as_f64()
            .unwrap(),
        24.0,
    );
    approx(
        handle_op("gamma", &json!({"z":0.5})).unwrap()["gamma"]
            .as_f64()
            .unwrap(),
        std::f64::consts::PI.sqrt(),
    );
    approx(
        handle_op("gamma", &json!({"z":1.5})).unwrap()["gamma"]
            .as_f64()
            .unwrap(),
        std::f64::consts::PI.sqrt() / 2.0,
    );
    approx(
        handle_op("gamma", &json!({"z":-0.5})).unwrap()["gamma"]
            .as_f64()
            .unwrap(),
        -2.0 * std::f64::consts::PI.sqrt(),
    );
}
#[test]
fn derivative_exact() {
    let o = handle_op(
        "derivative",
        &json!({"f":[0,1,4],"t":[0,1,2],"alpha":0.5}),
    )
    .unwrap();
    let d = o["derivative"].as_array().unwrap();
    approx(d[0].as_f64().unwrap(), 0.0);
    approx(d[1].as_f64().unwrap(), 0.7978845608028654);
    approx(d[2].as_f64().unwrap(), 2.8543125483703773);
    let o = handle_op(
        "derivative",
        &json!({"f":[7,7,7],"t":[0,1,3],"alpha":0.25}),
    )
    .unwrap();
    assert_eq!(o["derivative"], json!([0.0, 0.0, 0.0]));
}
#[test]
fn decay_exact() {
    let o = handle_op("decay", &json!({"t":[1,4],"alpha":0.5})).unwrap();
    approx(
        o["decay"][0].as_f64().unwrap(),
        0.5641895835477563,
    );
    approx(
        o["decay"][1].as_f64().unwrap(),
        0.28209479177387814,
    );
    let o = handle_op("decay", &json!({"t":[3],"alpha":2,"scale":2})).unwrap();
    approx(o["decay"][0].as_f64().unwrap(), 6.0);
    let o = handle_op("decay", &json!({"t":[0],"alpha":1,"scale":3})).unwrap();
    approx(o["decay"][0].as_f64().unwrap(), 3.0);
}
#[test]
fn ssm_step_exact() {
    let base = json!({"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[3]]});
    let mut inp = base.clone();
    inp["h_history"] = json!([]);
    let o = handle_op("ssm_step", &inp).unwrap();
    assert_eq!(o["h_new"], json!([2.0]));
    assert_eq!(o["y_new"], json!([6.0]));
    inp["h_history"] = json!([[1]]);
    let o = handle_op("ssm_step", &inp).unwrap();
    assert_eq!(o["h_new"], json!([3.0]));
    assert_eq!(o["y_new"], json!([9.0]));
    inp["h_history"] = json!([[1], [3]]);
    inp["C"] = json!([[1]]);
    let o = handle_op("ssm_step", &inp).unwrap();
    assert_eq!(o["h_new"], json!([4.0]));
    assert_eq!(o["y_new"], json!([4.0]));
}
#[test]
fn gamma_and_derivative_malformed_rejected() {
    for z in [json!(0), json!(-1), json!(-2), json!(1000), json!("5")] {
        assert!(handle_op("gamma", &json!({"z":z})).is_err(), "z={z}");
    }
    for alpha in [json!(0), json!(1), json!(1.5), json!(-0.5), json!("0.5")] {
        assert!(
            handle_op(
                "derivative",
                &json!({"f":[0,1],"t":[0,1],"alpha":alpha})
            )
            .is_err(),
            "alpha={alpha}"
        );
    }
    assert!(handle_op(
        "derivative",
        &json!({"f":[],"t":[],"alpha":0.5})
    )
    .is_err());
    assert!(handle_op(
        "derivative",
        &json!({"f":[0,1],"t":[0,0],"alpha":0.5})
    )
    .is_err());
    assert!(handle_op(
        "derivative",
        &json!({"f":[0,1,2],"t":[0,2,1],"alpha":0.5})
    )
    .is_err());
    assert!(handle_op(
        "derivative",
        &json!({"f":[0,1],"t":[0],"alpha":0.5})
    )
    .is_err());
}
#[test]
fn decay_and_ssm_malformed_rejected() {
    assert!(handle_op("decay", &json!({"t":[-1],"alpha":0.5})).is_err());
    assert!(handle_op("decay", &json!({"t":[0],"alpha":0.5})).is_err());
    assert!(handle_op("decay", &json!({"t":[1],"alpha":0})).is_err());
    assert!(handle_op("decay", &json!({"t":[1],"alpha":-1})).is_err());
    assert!(handle_op("decay", &json!({"t":[],"alpha":0.5})).is_err());
    assert!(handle_op("decay", &json!({"t":[1],"alpha":0.5,"scale":"2"})).is_err());
    let ok = json!({"h_history":[[1]],"x":[2],"alpha":0.5,"A":[[1]],"B":[[1]],"C":[[1]]});
    for (k, v) in [
        ("dt", json!(0)),
        ("dt", json!(-0.1)),
        ("dt", json!("0.1")),
        ("alpha", json!(0)),
        ("alpha", json!(-0.5)),
        ("A", json!([[1, 0]])),
        ("A", json!([[1], [1]])),
        ("B", json!([[1, 0]])),
        ("B", json!([])),
        ("C", json!([[1, 0]])),
        ("C", json!([])),
        ("h_history", json!([[1, 2]])),
        ("h_history", json!([[1], []])),
        ("x", json!([])),
    ] {
        let mut inp = ok.clone();
        inp[k] = v;
        assert!(handle_op("ssm_step", &inp).is_err(), "{k}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
