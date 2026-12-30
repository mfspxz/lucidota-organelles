//! Wave71: closed schemas, cancelling terms, exact bound/overflow, caps/order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_shap::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let w = handle_op("kernel_weight", &json!({"subset_size":1,"feature_count":3})).unwrap();
    assert!((w["weight"].as_f64().unwrap() - 1.0 / 6.0).abs() < 1e-12);
    let s = handle_op(
        "exact_shapley",
        &json!({"values":[0,2,4,10],"feature_index":0,"feature_count":2}),
    )
    .unwrap();
    assert!((s["shapley_value"].as_f64().unwrap() - 4.0).abs() < 1e-12);
    let m = handle_op(
        "mean_abs",
        &json!({"feature_names":["a","b"],"tensor":[[1,-2,99],[3,4,-99]]}),
    )
    .unwrap();
    assert_eq!(m["ranked"][0]["feature"], "b");
}
#[test]
fn schema_closed_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert_eq!(
        m.contracts[1].input_schema["properties"]["values"]["maxItems"],
        100000
    );
    for f in ["feature_names", "tensor"] {
        assert!(
            m.contracts[2].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn exact_shapley_cancelling_terms_finite() {
    // f=10: early terms sum to 0.9*2e308 (overflows plain accumulation),
    // last term -0.1*2e308; true phi0 = 1.6e308 finite.
    // (f>=17 values cap is pinned wave41 semantics, preserved.)
    let mut values: Vec<f64> = (0..1024)
        .map(|m| if m & 1 == 1 { 1e308 } else { -1e308 })
        .collect();
    values[1022] = 1e308;
    values[1023] = -1e308;
    let s = handle_op(
        "exact_shapley",
        &json!({"values":values,"feature_index":0,"feature_count":10}),
    )
    .unwrap();
    let phi = s["shapley_value"].as_f64().unwrap();
    assert!(
        phi.is_finite() && (phi / 1.6e308 - 1.0).abs() < 1e-9,
        "{phi}"
    );
}
#[test]
fn exact_bound_and_overflow_keeps_finite() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "exact_shapley",
        &json!({"values":[0,big],"feature_index":0,"feature_count":1})
    )
    .is_err());
    assert!(handle_op(
        "mean_abs",
        &json!({"feature_names":["a"],"tensor":[[big,0]]})
    )
    .is_err());
    // phi0 = 0.5*(1e308-(-1e308)) + 0.5*0 = 1e308 finite.
    let s = handle_op(
        "exact_shapley",
        &json!({"values":[-1e308,1e308,0.0,0.0],"feature_index":0,"feature_count":2}),
    )
    .unwrap();
    assert_eq!(s["shapley_value"], 1e308);
    // mean_abs sum-overflow rejection is pinned pre-existing semantics, kept.
}
#[test]
fn caps_and_validation_order() {
    assert!(handle_op(
        "mean_abs",
        &json!({"feature_names":["x".repeat(4097)],"tensor":[[1,0]]})
    )
    .is_err());
    let e = handle_op(
        "exact_shapley",
        &json!({"values":"x","feature_index":"0","feature_count":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("feature_index"), "{}", e.message);
    let e = handle_op("kernel_weight", &json!({"feature_count":"3"})).unwrap_err();
    assert!(e.message.contains("feature_count"), "{}", e.message);
    // 3-D tensor element total cap still enforced.
    let row: Vec<_> = (0..50_001).map(|_| json!([1, 0])).collect();
    assert!(handle_op("mean_abs", &json!({"feature_names":["a"],"tensor":[row]})).is_err());
}
#[test]
fn guard_efficiency_and_kernel_symmetry() {
    let vals = [0, 1, 2, 3, 4, 5, 6, 7];
    let sum: f64 = (0..3)
        .map(|j| {
            handle_op(
                "exact_shapley",
                &json!({"values":vals,"feature_index":j,"feature_count":3}),
            )
            .unwrap()["shapley_value"]
                .as_f64()
                .unwrap()
        })
        .sum();
    assert!((sum - 7.0).abs() < 1e-12);
    for k in 0..5 {
        let a = handle_op("kernel_weight", &json!({"subset_size":k,"feature_count":5})).unwrap()
            ["weight"]
            .as_f64()
            .unwrap();
        let b = handle_op(
            "kernel_weight",
            &json!({"subset_size":4-k,"feature_count":5}),
        )
        .unwrap()["weight"]
            .as_f64()
            .unwrap();
        assert!((a - b).abs() < 1e-15);
    }
}
