use ref_collective_resolution::{handle_op, manifest};
use serde_json::json;
fn inp(pairs: serde_json::Value) -> serde_json::Value {
    json!({"records":["a","b","c"],"pairs":pairs})
}
#[test]
fn valid_semantics_preserved74() {
    let o = handle_op("resolve", &inp(json!([{"a":"a","b":"b","weight":2},{"a":"b","b":"c","weight":2},{"a":"a","b":"c","weight":-5}]))).unwrap();
    assert_eq!(o["objective"], json!(2.0));
    assert_eq!(o["partitions_evaluated"], json!(5));
    let mut v = inp(json!([{"a":"a","b":"b","weight":2}]));
    v["clusters"] = json!([["a", "b"], ["c"]]);
    assert_eq!(handle_op("score", &v).unwrap()["is_optimal"], json!(true));
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let by = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(by("resolve")["properties"].get("pairs").is_some());
    assert!(by("score")["properties"].get("clusters").is_some());
}
#[test]
fn identity_and_echo_bounds74() {
    assert!(handle_op("resolve", &json!({"records":["x".repeat(4097)],"pairs":[]})).is_err());
    assert!(handle_op("resolve", &json!({"records":["a\nb","b"],"pairs":[]})).is_err());
    let mut inp = json!({"records":["a"],"pairs":[]});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("resolve", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn numeric_exact_and_cancellation74() {
    assert!(handle_op(
        "resolve",
        &inp(json!([{"a":"a","b":"b","weight":9007199254740993u64}]))
    )
    .is_err());
    // abs-sum overflow rejected although optimum objective is finite 1e308
    let pairs = json!([{"a":"a","b":"b","weight":1e308},{"a":"a","b":"c","weight":1e308},{"a":"b","b":"c","weight":-1e308}]);
    let o = handle_op("resolve", &inp(pairs.clone())).unwrap();
    assert_eq!(o["clusters"], json!([["a", "b"], ["c"]])); // tie at 1e308: fewer merges wins (pinned)
    assert!((o["objective"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-12);
    let mut v = inp(pairs);
    v["clusters"] = json!([["a", "b", "c"]]);
    let o = handle_op("score", &v).unwrap();
    assert!((o["objective"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-12);
    assert_eq!(o["is_optimal"], json!(true));
    // absolute 1e-12 epsilon labelled a strictly suboptimal partition optimal
    let mut v = inp(
        json!([{"a":"a","b":"b","weight":0.9999999999995},{"a":"a","b":"c","weight":1.0},{"a":"b","b":"c","weight":-10.0}]),
    );
    v["clusters"] = json!([["a", "b"], ["c"]]);
    assert_eq!(handle_op("score", &v).unwrap()["is_optimal"], json!(false));
}
#[test]
fn clusters_first_masking74() {
    let e = handle_op("score", &json!({"records":[],"pairs":[],"clusters":"x"})).unwrap_err();
    assert!(e.message.contains("clusters"), "{}", e.message);
    let e = handle_op(
        "score",
        &json!({"records":["a"],"pairs":"x","clusters":[[123]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("clusters"), "{}", e.message);
}
#[test]
fn guard_property74() {
    let o = handle_op("resolve", &inp(json!([]))).unwrap();
    assert_eq!(o["clusters"], json!([["a"], ["b"], ["c"]]));
    assert!(o["margin"].as_f64().unwrap() >= 0.0);
    let mut v = inp(json!([{"a":"a","b":"b","weight":-0.0}]));
    v["clusters"] = json!([["a", "b"], ["c"]]);
    assert!(handle_op("score", &v).unwrap()["objective"]
        .as_f64()
        .unwrap()
        .is_sign_positive());
}
