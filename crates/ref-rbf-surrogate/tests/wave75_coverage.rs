use ref_rbf_surrogate::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved75() {
    assert_eq!(
        handle_op("gaussian", &json!({"r":0})).unwrap()["value"],
        json!(1.0)
    );
    let o = handle_op(
        "fit_predict",
        &json!({"points":[[0],[1]],"values":[0,1],"queries":[[0],[1]]}),
    )
    .unwrap();
    assert_eq!(o["epsilon"], json!(1.0));
    let preds = o["predictions"].as_array().unwrap();
    assert!(preds[0].as_f64().unwrap().abs() < 0.01);
    assert!((preds[1].as_f64().unwrap() - 1.0).abs() < 0.01);
    // absent minimize defaults true
    let o = handle_op(
        "grid_search",
        &json!({"points":[[0],[1]],"values":[0,1],"candidates":[[0],[1]]}),
    )
    .unwrap();
    assert_eq!(o["point"], json!([0.0]));
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("gaussian", vec!["r", "epsilon"]),
        ("euclidean", vec!["a", "b"]),
        ("solve_linear", vec!["a", "b"]),
        (
            "fit_predict",
            vec!["points", "values", "queries", "epsilon", "ridge"],
        ),
        (
            "grid_search",
            vec![
                "points",
                "values",
                "candidates",
                "epsilon",
                "ridge",
                "minimize",
            ],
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
fn exact_and_optional_first75() {
    assert!(handle_op("gaussian", &json!({"r":9007199254740993u64})).is_err());
    assert!(handle_op("euclidean", &json!({"a":[9007199254740993u64],"b":[0]})).is_err());
    let e = handle_op("gaussian", &json!({"epsilon":"x"})).unwrap_err();
    assert!(e.message.contains("epsilon"), "{}", e.message);
    let e = handle_op("fit_predict", &json!({"ridge":"x"})).unwrap_err();
    assert!(e.message.contains("ridge"), "{}", e.message);
    let e = handle_op("grid_search", &json!({"minimize":"x"})).unwrap_err();
    assert!(e.message.contains("minimize"), "{}", e.message);
}
#[test]
fn scale_blind_pivot75() {
    // tiny but perfectly conditioned: absolute 1e-12 pivot called it singular
    let o = handle_op("solve_linear", &json!({"a":[[1e-300]],"b":[1e-300]})).unwrap();
    assert!((o["x"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op(
        "solve_linear",
        &json!({"a":[[1e-200,0],[0,1e-200]],"b":[1e-200,2e-200]}),
    )
    .unwrap();
    assert!((o["x"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((o["x"][1].as_f64().unwrap() - 2.0).abs() < 1e-12);
    // huge but relatively singular (rel. gap 1e-13): absolute pivot passed it
    assert!(handle_op(
        "solve_linear",
        &json!({"a":[[1e6,1e6],[1e6,1000000.0000001]],"b":[2e6,2e6]})
    )
    .is_err());
}
#[test]
fn echo_and_shape_cap75() {
    let mut inp = json!({"r":1});
    inp["z".repeat(5000)] = json!(1);
    assert!(handle_op("gaussian", &inp).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    // matrix total-element cap from shape, before converting a mistyped tail
    let row = vec![json!(1); 100000];
    let e = handle_op("solve_linear", &json!({"a":[row,["bad"]],"b":[1]})).unwrap_err();
    assert!(e.message.contains("100000"), "{}", e.message);
}
#[test]
fn guard_property75() {
    for (r, eps) in [(0.0, 1.0), (1.0, 1.0), (3.0, 0.5), (0.1, 10.0)] {
        let v = handle_op("gaussian", &json!({"r":r,"epsilon":eps})).unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!((0.0..=1.0).contains(&v), "{r} {eps} {v}");
    }
    let d = handle_op("euclidean", &json!({"a":[0,0],"b":[3,4]})).unwrap()["distance"]
        .as_f64()
        .unwrap();
    assert!((d - 5.0).abs() < 1e-12);
    // fit work cap still rejects oversize systems
    let pts: Vec<serde_json::Value> = (0..300).map(|i| json!([i as f64])).collect();
    let vals: Vec<serde_json::Value> = (0..300).map(|_| json!(1)).collect();
    assert!(handle_op(
        "fit_predict",
        &json!({"points":pts,"values":vals,"queries":[[0]]})
    )
    .is_err());
}
