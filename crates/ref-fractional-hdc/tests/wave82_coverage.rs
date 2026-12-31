use ref_fractional_hdc::{handle_op, manifest};
use serde_json::json;
fn approx_rel(v: &serde_json::Value, want: &[[f64; 2]]) {
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), want.len());
    let scale = want
        .iter()
        .flat_map(|w| w.iter())
        .map(|x| x.abs())
        .fold(1.0f64, f64::max);
    for (got, w) in a.iter().zip(want) {
        for i in 0..2 {
            let g = got[i].as_f64().unwrap();
            assert!((g - w[i]).abs() <= 1e-9 * scale, "{g} vs {}", w[i]);
        }
    }
}
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op("bind", &json!({"X":[[1,0],[0,0]],"Y":[[0,1],[1,0]]})).unwrap();
    approx_rel(&v["result"], &[[0.0, 1.0], [1.0, 0.0]]);
    let v = handle_op("similarity", &json!({"X":[[3,0],[4,0]],"Y":[[4,0],[3,0]]})).unwrap();
    assert!((v["similarity"].as_f64().unwrap() - 0.96).abs() < 1e-12);
    let v = handle_op(
        "cleanup",
        &json!({"query":[[1,0],[0,0]],
        "codebook":[[[1,0],[0,0]],[[0,0],[1,0]]]}),
    )
    .unwrap();
    assert_eq!(v["index"], json!(0));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let fp = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "fractional_power")
        .unwrap();
    for k in ["Y", "alpha"] {
        assert!(fp["input_schema"]["properties"].get(k).is_some(), "{k}");
    }
    let mut i = json!({"X":[[1,0]],"Y":[[1,0]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("bind", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_alpha_and_weights_shape82() {
    let e = handle_op("fractional_power", &json!({"Y":[[1,"x"]],"alpha":"0.5"})).unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
    let e = handle_op(
        "fractional_blend",
        &json!({"X":[[1,"x"]],"Y":[[1,0]],"alpha":1e7}),
    )
    .unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
    // Weights were converted/cloned with no length cap before matching.
    let e = handle_op(
        "bundle",
        &json!({"hvs":[[[1,0]]],
        "weights":vec![1.0; 10001]}),
    )
    .unwrap_err();
    assert!(e.message.contains("capped"), "{}", e.message);
}
#[test]
fn exact_integer_magnitude82() {
    assert!(handle_op("bind", &json!({"X":[[9007199254740993u64,0]],"Y":[[1,0]]})).is_err());
    assert!(handle_op("similarity", &json!({"X":[9007199254740993u64],"Y":[1]})).is_err());
    assert!(handle_op(
        "bundle",
        &json!({"hvs":[[[1,0]]],
        "weights":[9007199254740993u64]})
    )
    .is_err());
}
#[test]
fn dft_overflow_scaled_fallback82() {
    // DFT sums overflowed although bind/frac/unbind results are finite
    // under cancellation (delta identity).
    let big = json!([[1e308, 0], [-1e308, 0]]);
    let delta = json!([[1, 0], [0, 0]]);
    let v = handle_op("bind", &json!({"X":big,"Y":delta})).unwrap();
    approx_rel(&v["result"], &[[1e308, 0.0], [-1e308, 0.0]]);
    let v = handle_op("fractional_power", &json!({"Y":big,"alpha":1})).unwrap();
    approx_rel(&v["result"], &[[1e308, 0.0], [-1e308, 0.0]]);
    let v = handle_op("unbind", &json!({"Z":big,"Y":delta})).unwrap();
    approx_rel(&v["result"], &[[1e308, 0.0], [-1e308, 0.0]]);
    // Genuine overflow still rejected.
    assert!(handle_op(
        "bind",
        &json!({"X":[[1e308,0],[1e308,0]],
        "Y":[[1e308,0],[1e308,0]]})
    )
    .is_err());
}
#[test]
fn pinned_semantics_guard82() {
    // Pinned: similarity huge-component rejection, cleanup tie picks first,
    // alpha magnitude cap, random_hv rejected, scalar elements are real pairs.
    assert!(handle_op("similarity", &json!({"X":[[1e308,0]],"Y":[[1,0]]})).is_err());
    let v = handle_op(
        "cleanup",
        &json!({"query":[[1,0]],
        "codebook":[[[1,0]],[[1,0]]]}),
    )
    .unwrap();
    assert_eq!(v["index"], json!(0));
    assert!(handle_op("fractional_power", &json!({"Y":[[1,0]],"alpha":1e308})).is_err());
    assert!(handle_op("random_hv", &json!({})).is_err());
    let v = handle_op("bind", &json!({"X":[1,0],"Y":[[0,1],[1,0]]})).unwrap();
    approx_rel(&v["result"], &[[0.0, 1.0], [1.0, 0.0]]);
}
