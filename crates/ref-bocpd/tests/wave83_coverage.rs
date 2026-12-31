use ref_bocpd::{bocpd, handle_op, manifest, robust_sigma, BocpdConfig, Graph};
use serde_json::json;
#[test]
fn valid_semantics_preserved83() {
    let mut y = vec![0.0; 20];
    y.extend(vec![10.0; 20]);
    let v = handle_op("bocpd", &json!({"series":y})).unwrap();
    assert_eq!(v["cp_probs"].as_array().unwrap().len(), 40);
    assert_eq!(v["n"], json!(40));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
        for k in ["series", "lambda", "cp_threshold", "min_gap", "max_run"] {
            assert!(s["properties"].get(k).is_some(), "{k}");
        }
    }
    let mut i = json!({"series":[0.0,1.0]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("bocpd", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_config_first83() {
    let e = handle_op("bocpd", &json!({"series":["x",1.0],"lambda":"x"})).unwrap_err();
    assert!(e.message.contains("lambda"), "{}", e.message);
    let e = handle_op("bocpd", &json!({"series":[1.0],"cp_threshold":"x"})).unwrap_err();
    assert!(e.message.contains("cp_threshold"), "{}", e.message);
    let e = handle_op("bocpd", &json!({"series":["x",1.0],"min_gap":"x"})).unwrap_err();
    assert!(e.message.contains("min_gap"), "{}", e.message);
    let e = handle_op("bocpd", &json!({"series":["x",1.0],"max_run":"x"})).unwrap_err();
    assert!(e.message.contains("max_run"), "{}", e.message);
}
#[test]
fn exact_integer_series83() {
    assert!(handle_op(
        "bocpd",
        &json!({"series":[9007199254740993i64,9007199254740993i64]})
    )
    .is_err());
    assert!(handle_op("bocpd", &json!({"series":[-9007199254740993i64,0]})).is_err());
}
#[test]
fn scale_invariance_overflow_underflow83() {
    // Probabilities are scale-invariant; huge/tiny series lost them entirely.
    let y: Vec<_> = (0..20)
        .map(|i| {
            if i % 2 == 0 {
                json!(1e308)
            } else {
                json!(-1e308)
            }
        })
        .collect();
    let v = handle_op("bocpd", &json!({"series":y})).unwrap();
    assert!(v["cp_probs"].as_array().unwrap().iter().all(|p| p
        .as_f64()
        .is_some_and(|x| x.is_finite() && (0.0..=1.0).contains(&x))));
    let mut y = vec![0.0; 20];
    y.extend(vec![1e-300; 20]);
    let v = handle_op("bocpd", &json!({"series":y})).unwrap();
    let max = v["cp_probs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_f64())
        .fold(0.0f64, f64::max);
    assert!(max > 0.5, "tiny step cp max {max}");
    assert!(robust_sigma(&[1e308, -1e308, 1e308, -1e308]) > 1e307);
    // Direct-API invalid config must not produce NaN probabilities.
    let cfg = BocpdConfig {
        lambda: f64::NAN,
        cp_threshold: f64::NAN,
        min_gap: 0,
        max_run: 0,
    };
    let (_c, p) = bocpd(&[0.0, 0.0, 10.0, 10.0], &cfg);
    assert_eq!(p.len(), 4);
    assert!(p.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)));
    // Direct-API graph accessors panicked out of range.
    let g = Graph {
        nodes: vec![],
        type_names: vec![],
        edges: vec![],
        und_simple: vec![],
        und_typed: vec![],
    };
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
}
#[test]
fn pinned_semantics_guard83() {
    let v = handle_op(
        "bocpd",
        &json!({"series":[1.0,1.0,1.0],"cp_threshold":1.0,"min_gap":0,"max_run":1}),
    )
    .unwrap();
    assert_eq!(v["candidates"], json!([]));
    let v = handle_op("bocpd", &json!({"series":[0.0,1.0],"cp_threshold":0.0})).unwrap();
    assert_eq!(v["n"], json!(2));
}
