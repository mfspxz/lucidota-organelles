use ref_thanatosis::handle_op;
use serde_json::json;

#[test]
fn acceptance_cooling_exact() {
    let out = handle_op("acceptance", &json!({"delta_e": 1.0, "temperature": 1.0})).unwrap();
    assert_eq!(out["probability"], json!(0.36787944117144233));
    let out = handle_op("acceptance", &json!({"delta_e": -5.0, "temperature": 0.0})).unwrap();
    assert_eq!(out["probability"], json!(1.0));
    let out = handle_op("cooling", &json!({"k": 2, "t0": 2.0, "alpha": 0.5})).unwrap();
    assert_eq!(out["temperature"], json!(0.5));
    // Defaults t0=1.0 alpha=0.95 preserved.
    let out = handle_op("cooling", &json!({"k": 1})).unwrap();
    assert_eq!(out["temperature"], json!(0.95));
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "acceptance",
        &json!({"delta_e": 1.0, "temperature": 1.0, "temp": 2.0})
    )
    .is_err());
    assert!(handle_op("cooling", &json!({"k": 1, "alphaa": 0.5})).is_err());
    assert!(handle_op(
        "decide",
        &json!({"delta_e": 1.0, "k": 1, "seed": 42, "dormancy_floo": 0.1})
    )
    .is_err());
    assert!(handle_op("cooling", &json!([])).is_err());
}

#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("decid", &json!({})).unwrap_err().code,
        "not_found"
    );
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op("cooling", &json!({"k": 0, "t0": -0.0, "alpha": 0.5})).unwrap();
    assert_eq!(
        out["temperature"].as_f64().unwrap().to_bits(),
        0.0f64.to_bits()
    );
    let out = handle_op("acceptance", &json!({"delta_e": -0.0, "temperature": 1.0})).unwrap();
    assert_eq!(out["probability"], json!(1.0));
}

#[test]
fn decide_seed_sign_exact() {
    // CPython Random(-42).random() == Random(42).random() == 0.6394267984578837;
    // p = exp(-1) = 0.3678... < draw, so accept=false for both signs.
    for seed in [42, -42] {
        let out = handle_op(
            "decide",
            &json!({"delta_e": 1.0, "k": 0, "t0": 1.0,
            "alpha": 0.95, "seed": seed}),
        )
        .unwrap();
        assert_eq!(out["accept"], json!(false), "seed {seed}");
        assert_eq!(out["probability"], json!(0.36787944117144233));
        assert_eq!(out["dormant"], json!(false));
    }
}

#[test]
fn cooling_boundaries_exact() {
    // alpha=0,k=0 -> 0^0 = 1 (CPython 0.0**0 == 1.0); alpha=1 any k -> t0.
    let out = handle_op("cooling", &json!({"k": 0, "t0": 3.0, "alpha": 0.0})).unwrap();
    assert_eq!(out["temperature"], json!(3.0));
    let out = handle_op("cooling", &json!({"k": 1000000, "t0": 3.0, "alpha": 1.0})).unwrap();
    assert_eq!(out["temperature"], json!(3.0));
    assert!(handle_op("cooling", &json!({"k": -1})).is_err());
    assert!(handle_op(
        "decide",
        &json!({"delta_e": 1.0, "k": 0, "seed": 1,
        "dormancy_floor": -0.1})
    )
    .is_err());
}
