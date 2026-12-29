use ref_thanatosis::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn acceptance_exact() {
    approx(
        handle_op("acceptance", &json!({"delta_e":-1,"temperature":0.5})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        handle_op("acceptance", &json!({"delta_e":0,"temperature":0.5})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        handle_op("acceptance", &json!({"delta_e":1,"temperature":1})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        0.36787944117144233,
    );
    approx(
        handle_op("acceptance", &json!({"delta_e":2,"temperature":0})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op("acceptance", &json!({"delta_e":-5,"temperature":0})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        1.0,
    );
}
#[test]
fn cooling_exact() {
    approx(
        handle_op("cooling", &json!({"k":2,"t0":8,"alpha":0.5})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    approx(
        handle_op("cooling", &json!({"k":0,"t0":8,"alpha":0.5})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        8.0,
    );
    approx(
        handle_op("cooling", &json!({"k":1,"t0":8,"alpha":0})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op("cooling", &json!({"k":10,"t0":3,"alpha":1})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        3.0,
    );
    approx(
        handle_op("cooling", &json!({"k":1})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        0.95,
    );
}
#[test]
fn decide_exact() {
    // CPython random.Random(0).random() = 0.8444218515250481
    let o = handle_op("decide", &json!({"delta_e":0,"k":0,"seed":0})).unwrap();
    assert_eq!(o["accept"], json!(true));
    approx(o["probability"].as_f64().unwrap(), 1.0);
    approx(o["temperature"].as_f64().unwrap(), 1.0);
    assert_eq!(o["dormant"], json!(false));
    let o = handle_op("decide", &json!({"delta_e":10,"k":0,"seed":0})).unwrap();
    assert_eq!(o["accept"], json!(false));
    approx(o["probability"].as_f64().unwrap(), 4.5399929762484854e-5);
    let o = handle_op(
        "decide",
        &json!({"delta_e":1,"k":0,"t0":0.04,"alpha":1,"seed":0}),
    )
    .unwrap();
    assert_eq!(o["accept"], json!(false));
    assert_eq!(o["dormant"], json!(true));
    approx(o["temperature"].as_f64().unwrap(), 0.04);
}
#[test]
fn cooling_huge_k_exact() {
    approx(
        handle_op("cooling", &json!({"k":3000000000i64,"t0":1,"alpha":0.5})).unwrap()
            ["temperature"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op(
            "cooling",
            &json!({"k":3000000000i64,"t0":1,"alpha":0.999999999}),
        )
        .unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        0.04978707251740688,
    );
    approx(
        handle_op("cooling", &json!({"k":3000000000i64,"t0":3,"alpha":1})).unwrap()["temperature"]
            .as_f64()
            .unwrap(),
        3.0,
    );
}
#[test]
fn acceptance_cooling_malformed_rejected() {
    assert!(handle_op("acceptance", &json!({"delta_e":1,"temperature":-1})).is_err());
    assert!(handle_op("acceptance", &json!({"delta_e":"1","temperature":1})).is_err());
    assert!(handle_op("acceptance", &json!({"temperature":1})).is_err());
    for inp in [
        json!({"k":-1}),
        json!({"k":1.5}),
        json!({"k":"1"}),
        json!({"k":true}),
        json!({"k":1,"t0":-1}),
        json!({"k":1,"t0":"8"}),
        json!({"k":1,"alpha":-0.1}),
        json!({"k":1,"alpha":1.1}),
        json!({"k":1,"alpha":"0.5"}),
        json!({}),
    ] {
        assert!(handle_op("cooling", &inp).is_err(), "{inp}");
    }
}
#[test]
fn decide_malformed_rejected() {
    for inp in [
        json!({"delta_e":1,"k":0}),
        json!({"delta_e":1,"k":0,"seed":1.5}),
        json!({"delta_e":1,"k":0,"seed":"0"}),
        json!({"delta_e":1,"k":0,"seed":true}),
        json!({"delta_e":1,"k":0,"seed":0,"dormancy_floor":-0.1}),
        json!({"delta_e":1,"k":0,"seed":0,"dormancy_floor":"0.05"}),
        json!({"delta_e":1,"k":-1,"seed":0}),
    ] {
        assert!(handle_op("decide", &inp).is_err(), "{inp}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
