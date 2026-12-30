use ref_evolved_hoeffding_gini::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved76() {
    // absent delta/n_samples/tie defaults on hybrid and score
    let o = handle_op(
        "hybrid",
        &json!({"parent":[10,10],"splits":{"a":[[10,0],[0,10]]}}),
    )
    .unwrap();
    assert!(o.get("should_split").is_some());
    let o = handle_op(
        "score",
        &json!({"parent":[10,10],"left":[10,0],"right":[0,10]}),
    )
    .unwrap();
    assert!((o["gain"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    assert!(o["epsilon"].as_f64().unwrap() > 0.0);
    let o = handle_op("hybrid", &json!({"parent":[10,10],"splits":{}})).unwrap();
    assert_eq!(o["reason"], json!("no_candidates"));
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("bound", vec!["r", "delta", "n"]),
        (
            "should_split",
            vec![
                "best_gain",
                "second_best_gain",
                "r",
                "delta",
                "n",
                "tie_threshold",
            ],
        ),
        ("gini_coefficient", vec!["values"]),
        ("impurity", vec!["counts"]),
        ("gain", vec!["parent", "left", "right"]),
        ("gains", vec!["parent", "splits"]),
        (
            "hybrid",
            vec!["parent", "splits", "delta", "n_samples", "tie_threshold"],
        ),
        (
            "score",
            vec!["parent", "left", "right", "delta", "n_samples"],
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
fn exact_integer_identity_echo76() {
    assert!(handle_op("impurity", &json!({"counts":[9007199254740993u64,1]})).is_err());
    assert!(handle_op(
        "gini_coefficient",
        &json!({"values":[9007199254740993u64,1]})
    )
    .is_err());
    let mut splits = serde_json::Map::new();
    splits.insert("a".repeat(4097), json!([[10, 0], [0, 10]]));
    assert!(handle_op("gains", &json!({"parent":[10,10],"splits":splits})).is_err());
    assert!(handle_op(
        "gains",
        &json!({"parent":[10,10],"splits":{"a\nb":[[10,0],[0,10]]}})
    )
    .is_err());
    let mut i = json!({"values":[1]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("gini_coefficient", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn hoeffding_intermediate_overflow76() {
    // r*r overflowed although epsilon itself is finite at huge n
    let o = handle_op(
        "bound",
        &json!({"r":1e200,"delta":0.05,"n":9223372036854775807i64}),
    )
    .unwrap();
    let eps = o["epsilon"].as_f64().unwrap();
    assert!(eps.is_finite() && eps > 1e189 && eps < 1e191, "{eps}");
    // 1/delta overflowed for subnormal delta although ln(1/delta) is ~744
    let o = handle_op("bound", &json!({"r":1,"delta":5e-324,"n":100})).unwrap();
    let eps = o["epsilon"].as_f64().unwrap();
    assert!((eps - 1.929).abs() < 0.01, "{eps}");
}
#[test]
fn optional_first76() {
    let e = handle_op("score", &json!({"parent":"x","delta":"y"})).unwrap_err();
    assert!(e.message.contains("delta"), "{}", e.message);
    let e = handle_op("score", &json!({"parent":"x","n_samples":"y"})).unwrap_err();
    assert!(e.message.contains("n_samples"), "{}", e.message);
    let e = handle_op(
        "should_split",
        &json!({"best_gain":"x","tie_threshold":"y"}),
    )
    .unwrap_err();
    assert!(e.message.contains("tie_threshold"), "{}", e.message);
}
#[test]
fn guard_property76() {
    let o = handle_op("impurity", &json!({"counts":[3,1,2]})).unwrap();
    let v = o["impurity"].as_f64().unwrap();
    assert!((0.0..=1.0).contains(&v));
    let e100 = handle_op("bound", &json!({"r":1,"delta":0.05,"n":100})).unwrap()["epsilon"]
        .as_f64()
        .unwrap();
    let e10000 = handle_op("bound", &json!({"r":1,"delta":0.05,"n":10000})).unwrap()["epsilon"]
        .as_f64()
        .unwrap();
    assert!(e10000 < e100);
    let g = handle_op("gini_coefficient", &json!({"values":[1,2,3,4]})).unwrap()["gini"]
        .as_f64()
        .unwrap();
    assert!((0.0..=1.0).contains(&g));
}
