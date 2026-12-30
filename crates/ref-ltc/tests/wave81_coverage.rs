use ref_ltc::{handle_op, manifest};
use serde_json::json;
fn weights() -> serde_json::Value {
    json!({"Wx_f": [[0.0]], "WI_f": [[0.0]], "b_f": [0.0],
           "Wx_tau": [[0.0]], "WI_tau": [[0.0]], "b_tau": [0.0]})
}
#[test]
fn valid_semantics_preserved81() {
    let v = handle_op("constants", &json!({})).unwrap();
    assert_eq!(v["MAX_HIDDEN_SIZE"], 512);
    let v = handle_op(
        "step",
        &json!({"x": [0.5], "I": [1.0], "dt": 0.0, "weights": weights()}),
    )
    .unwrap();
    assert_eq!(v["x"], json!([0.5]));
    let v = handle_op("feature_hash", &json!({"text": "x", "dim": 0})).unwrap();
    assert_eq!(v["vector"], json!([]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "step" => &["x", "I", "dt", "max_sub_dt", "weights"],
            "sequence" => &["sequence", "weights", "x0", "dt_scale"],
            "feature_hash" => &["text", "dim", "seed"],
            "evidence_intensity" => &["states"],
            "constants" => &[],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let mut i = json!({"text": "x"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("feature_hash", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first81() {
    let e = handle_op(
        "step",
        &json!({"x": [0], "I": [0], "dt": 0.1, "max_sub_dt": "x", "weights": "oops"}),
    )
    .unwrap_err();
    assert!(e.message.contains("max_sub_dt"), "{}", e.message);
    let e = handle_op(
        "sequence",
        &json!({"sequence": [], "weights": "oops", "dt_scale": -1.0}),
    )
    .unwrap_err();
    assert!(e.message.contains("dt_scale"), "{}", e.message);
    let e = handle_op(
        "feature_hash",
        &json!({"text": "x", "dim": 99999, "seed": 7}),
    )
    .unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    // States shape caps were checked after converting every element.
    let mut states: Vec<_> = (0..100_001).map(|_| json!([0.0])).collect();
    states[100_000] = json!(["x"]);
    let e = handle_op("evidence_intensity", &json!({"states": states})).unwrap_err();
    assert!(e.message.contains("exceed"), "{}", e.message);
}
#[test]
fn identity_shape_and_work_budgets81() {
    assert!(handle_op(
        "feature_hash",
        &json!({"text": "x", "seed": "s".repeat(4097)})
    )
    .is_err());
    assert!(handle_op("feature_hash", &json!({"text": "x", "seed": "s\u{1}"})).is_err());
    // Weight matrices were converted in full before any shape check.
    let mut w = weights();
    let mut rows: Vec<_> = (0..100_001).map(|_| json!([0.0])).collect();
    rows[100_000] = json!(["x"]);
    w["Wx_f"] = json!(rows);
    let e = handle_op(
        "step",
        &json!({"x": [0], "I": [0], "dt": 0.1, "weights": w}),
    )
    .unwrap_err();
    assert!(e.message.contains("shape"), "{}", e.message);
    // Sequence work (items x hidden x (hidden+input)) was unbudgeted.
    let h = 32;
    let mat = vec![vec![0.0; h]; h];
    let w = json!({"Wx_f": mat, "WI_f": mat, "b_f": vec![0.0; h],
                   "Wx_tau": mat, "WI_tau": mat, "b_tau": vec![0.0; h]});
    let seq: Vec<_> = (0..5000).map(|_| json!([0.0, vec![0.0; h]])).collect();
    assert!(handle_op("sequence", &json!({"sequence": seq, "weights": w})).is_err());
}
#[test]
fn overflow_fallback_and_exact_integer81() {
    // Norm sqrt(2)*1e308 is finite; dot-product overflow rejected it.
    let v = handle_op(
        "evidence_intensity",
        &json!({"states": [[1e308, 1e308], [-1e308, -1e308]]}),
    )
    .unwrap();
    let peak = v["peak_norm"].as_f64().unwrap();
    assert!(
        (peak / 1e308 - std::f64::consts::SQRT_2).abs() < 1e-12,
        "{peak}"
    );
    assert_eq!(v["drift"], 2.0);
    assert_eq!(v["mean_norm"], v["peak_norm"]);
    // Integer states beyond 2^53 rounded silently.
    assert!(handle_op(
        "evidence_intensity",
        &json!({"states": [[9007199254740993u64]]})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"x": [9007199254740993u64], "I": [0], "dt": 0.1, "weights": weights()})
    )
    .is_err());
    // Matvec terms overflow to inf + -inf = NaN although the gate
    // pre-activation is finite (0).
    let w = json!({"Wx_f": [[1e308, -1e308], [0.0, 0.0]], "WI_f": [[0.0], [0.0]],
                   "b_f": [0.0, 0.0], "Wx_tau": [[0.0, 0.0], [0.0, 0.0]],
                   "WI_tau": [[0.0], [0.0]], "b_tau": [0.0, 0.0]});
    let v = handle_op(
        "step",
        &json!({"x": [2.0, 2.0], "I": [0.0], "dt": 0.1, "weights": w}),
    )
    .unwrap();
    assert!(v["x"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x.as_f64().unwrap().is_finite()));
}
#[test]
fn guard_defaults_and_empty81() {
    let v = handle_op("evidence_intensity", &json!({"states": []})).unwrap();
    assert_eq!(v["peak_idx"], -1);
    let v = handle_op("feature_hash", &json!({"text": "x"})).unwrap();
    assert_eq!(v["vector"].as_array().unwrap().len(), 32);
    let v = handle_op("sequence", &json!({"sequence": [], "weights": weights()})).unwrap();
    assert_eq!(v["states"], json!([]));
}
