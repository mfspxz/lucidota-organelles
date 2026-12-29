use ref_ltc::handle_op;
use serde_json::json;

fn weights() -> serde_json::Value {
    json!({"Wx_f":[[0.0]],"WI_f":[[0.0]],"b_f":[0.0],
           "Wx_tau":[[0.0]],"WI_tau":[[0.0]],"b_tau":[0.0]})
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn constants_exact() {
    let v = handle_op("constants", &json!({})).unwrap();
    assert_eq!(v["MAX_FEATURE_DIM"], json!(1024));
    assert_eq!(v["MAX_HIDDEN_SIZE"], json!(512));
    assert_eq!(v["MAX_DELTA_T"].as_f64().unwrap(), 1.0);
    assert_eq!(v["MAX_SUB_STEPS"], json!(512));
    assert_eq!(v["MAX_SUB_DT"].as_f64().unwrap(), 0.2);
}

#[test]
fn step_exact_zero_weights() {
    // tau = sigmoid(0) + 0.01 = 0.51, f = 0.5, attractor 1:
    // x = 0 + 0.1 * (0.5 / 0.51)
    let v = handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,
        "weights": weights()}),
    )
    .unwrap();
    close(v["x"][0].as_f64().unwrap(), 0.09803921568627451);
    for dt in [0.0, -1.0] {
        let v = handle_op(
            "step",
            &json!({"x":[0.25],"I":[9.0],"dt":dt,
            "weights": weights()}),
        )
        .unwrap();
        assert_eq!(v["x"][0].as_f64().unwrap(), 0.25);
    }
    assert!(handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,
        "max_sub_dt":0.0,"weights":weights()})
    )
    .is_err());
}

#[test]
fn sequence_exact_recurrence() {
    // First item dt=0; second raw_dt=3600 * (1/3600) = 1.0, 10 substeps of
    // 0.1 under x += 0.1*(-x + 0.5*(1-x))/0.51 from 0.
    let v = handle_op(
        "sequence",
        &json!({"sequence":[[0.0,[0.0]],[3600.0,[0.0]]],
        "weights": weights()}),
    )
    .unwrap();
    assert_eq!(v["states"][0][0].as_f64().unwrap(), 0.0);
    close(v["states"][1][0].as_f64().unwrap(), 0.3230956429299034);
    close(v["x"][0].as_f64().unwrap(), 0.3230956429299034);
    assert!(handle_op(
        "sequence",
        &json!({"sequence":[[0.0,[0.0,1.0]]],
        "weights": weights()})
    )
    .is_err());
}

#[test]
fn feature_hash_exact_and_dim_bounds() {
    let v = handle_op("feature_hash", &json!({"text":"hello","dim":4})).unwrap();
    let expected = [
        0.490455787344783,
        -0.5424507793799801,
        0.459580482726707,
        0.5039702893095467,
    ];
    for (i, e) in expected.iter().enumerate() {
        close(v["vector"][i].as_f64().unwrap(), *e);
    }
    assert!(handle_op("feature_hash", &json!({"text":"x","dim":1025})).is_err());
    // Defect: dim=-1 cast to a huge usize and panicked / OOMed.
    assert!(handle_op("feature_hash", &json!({"text":"x","dim":-1})).is_err());
}

#[test]
fn evidence_intensity_exact() {
    let v = handle_op(
        "evidence_intensity",
        &json!({"states":[[3.0,4.0],[0.0,0.0],[4.0,3.0]]}),
    )
    .unwrap();
    close(v["final_norm"].as_f64().unwrap(), 5.0);
    close(v["mean_norm"].as_f64().unwrap(), 10.0 / 3.0);
    close(v["drift"].as_f64().unwrap(), 0.04);
    close(v["peak_norm"].as_f64().unwrap(), 5.0);
    assert_eq!(v["peak_idx"], json!(2));
    let v = handle_op("evidence_intensity", &json!({"states":[]})).unwrap();
    assert_eq!(v["peak_idx"], json!(-1));
    close(v["drift"].as_f64().unwrap(), 0.0);
}

#[test]
fn malformed_shapes_rejected_not_panic() {
    // x longer than hidden size indexed tau_pre[i] out of bounds.
    assert!(handle_op(
        "step",
        &json!({"x":[0.0,0.0],"I":[0.0],"dt":0.1,
        "weights": weights()})
    )
    .is_err());
    // I longer than input size / ragged weight rows.
    assert!(handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0,0.0],"dt":0.1,
        "weights": weights()})
    )
    .is_err());
    let mut w = weights();
    w["Wx_f"] = json!([[0.0, 0.0]]);
    assert!(handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,
        "weights": w})
    )
    .is_err());
    // Sequence item without the [t, I] pair panicked on pair[1].
    assert!(handle_op(
        "sequence",
        &json!({"sequence":[[0.0]],
        "weights": weights()})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
