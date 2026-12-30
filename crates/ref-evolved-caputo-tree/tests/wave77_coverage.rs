use ref_evolved_caputo_tree::{handle_op, manifest};
use serde_json::json;
fn tree() -> serde_json::Value {
    json!({"nodes":{"r":[0,0],"a":[3,4]},"edge_sequence":[["r","a"]],"root":"r"})
}
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op("contributions", &tree()).unwrap();
    assert_eq!(v["material"], json!([5.0]));
    let mut t = tree();
    t["edge_sequence"] = json!([]);
    assert_eq!(handle_op("cost", &t).unwrap()["cost"], json!(0.0));
    assert_eq!(
        handle_op("derivative", &json!({"values":[],"alpha":0.5})).unwrap()["derivative"],
        json!([])
    );
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("gamma", vec!["z"]),
        ("weights", vec!["num_steps", "alpha"]),
        (
            "contributions",
            vec!["nodes", "edge_sequence", "root", "path_weight"],
        ),
        (
            "cost",
            vec!["nodes", "edge_sequence", "root", "path_weight", "alpha"],
        ),
        ("derivative", vec!["values", "alpha", "dt", "window_size"]),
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
fn exact_identity_and_echo77() {
    let big = 9007199254740993u64;
    assert!(handle_op("derivative", &json!({"values":[0,big],"alpha":1})).is_err());
    assert!(handle_op("derivative", &json!({"values":[0,1],"alpha":1,"dt":big})).is_err());
    let mut t = tree();
    t["nodes"]["a"] = json!([big, 0]);
    assert!(handle_op("contributions", &t).is_err());
    let long = "x".repeat(4097);
    let mut t = json!({"nodes":{},"edge_sequence":[],"root":long.clone()});
    t["nodes"][long.clone()] = json!([0, 0]);
    assert!(handle_op("contributions", &t).is_err());
    let mut t = json!({"nodes":{},"edge_sequence":[],"root":"a\nb"});
    t["nodes"]["a\nb"] = json!([0, 0]);
    assert!(handle_op("contributions", &t).is_err());
    let mut i = json!({"z":1});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("gamma", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn shape_and_optional_first77() {
    let mut values = vec![json!("x")];
    values.extend((0..10_000).map(|_| json!(0)));
    let e = handle_op("derivative", &json!({"values":values,"alpha":0.5})).unwrap_err();
    assert!(e.message.contains("capped at 10000"), "{}", e.message);
    let e = handle_op("derivative", &json!({"values":"x","dt":"y"})).unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    let e = handle_op("derivative", &json!({"window_size":"x"})).unwrap_err();
    assert!(e.message.contains("window_size"), "{}", e.message);
}
#[test]
fn intermediate_overflow_finite77() {
    // dist sum overflowed; path_weight 0 made 0*inf = NaN although path is 0
    let t = json!({"nodes":{"r":[0,0],"a":[1.2e308,0],"b":[-1.2e308,0]},
        "edge_sequence":[["r","a"],["r","b"]],"root":"r","path_weight":0});
    let v = handle_op("contributions", &t).unwrap();
    assert_eq!(v["path"], json!([0.0, 0.0]));
    // 99 small edges + 1 far edge last: only the last mi+pi overflows,
    // its weight is 1/100 so the weighted total is finite. (First fixture
    // repeated the far edge 100x, making the total genuinely overflow;
    // own fixture error, corrected. Test failed before fix regardless.)
    let mut edges: Vec<serde_json::Value> = (0..99).map(|_| json!(["r", "a"])).collect();
    edges.push(json!(["r", "b"]));
    let t = json!({"nodes":{"r":[0,0],"a":[1,0],"b":[1.2e308,0]},"edge_sequence":edges,
        "root":"r","path_weight":1,"alpha":1});
    let v = handle_op("cost", &t).unwrap();
    let cost = v["cost"].as_f64().unwrap();
    assert!((cost / 2.4e306 - 1.0).abs() < 1e-9, "{cost}");
}
#[test]
fn guard_property77() {
    let v = handle_op("weights", &json!({"num_steps":5,"alpha":0.5})).unwrap();
    let w = v["weights"].as_array().unwrap();
    assert!(w.iter().all(|x| x.as_f64().unwrap() >= 0.0));
    assert!((w.iter().map(|x| x.as_f64().unwrap()).sum::<f64>() - 1.0).abs() < 1e-12);
    let g = handle_op("gamma", &json!({"z":5})).unwrap()["gamma"]
        .as_f64()
        .unwrap();
    assert!((g - 24.0).abs() < 1e-9, "{g}");
}
