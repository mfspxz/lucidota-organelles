use ref_hoeffding::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent delta/tie/second_best_gain/r defaults; empty gini pinned 0.
    let v = handle_op("bound", &json!({"r":0.5,"n":100})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap() > 0.0);
    let v = handle_op("should_split", &json!({"best_gain":0.4,"n":25})).unwrap();
    assert!(v["gain_gap"].as_f64().unwrap() > 0.0);
    assert_eq!(
        handle_op("gini_coefficient", &json!({"values":[]})).unwrap()["gini_coefficient"],
        json!(0.0)
    );
    // Genuine overflow still rejected: epsilon itself beyond f64.
    assert!(handle_op("bound", &json!({"r":1e308,"delta":1e-308,"n":1})).is_err());
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "bound" => &["r", "n", "delta"],
            "should_split" => &[
                "best_gain",
                "second_best_gain",
                "r",
                "n",
                "delta",
                "tie_threshold",
            ],
            "gini_coefficient" => &["values"],
            "gini_impurity" => &["labels"],
            "gini_gain" => &["parent", "left", "right"],
            "hybrid" => &["gains", "n", "delta", "tie_threshold"],
            "streaming" => &["examples", "delta", "tie_threshold"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo79() {
    let big = 9007199254740993u64;
    assert!(handle_op("bound", &json!({"r":big,"n":100})).is_err());
    assert!(handle_op("gini_coefficient", &json!({"values":[big,1]})).is_err());
    assert!(handle_op("hybrid", &json!({"gains":[big],"n":100})).is_err());
    assert!(handle_op("should_split", &json!({"best_gain":big,"n":100})).is_err());
    let mut i = json!({"r":0.5,"n":100});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("bound", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order79() {
    // Insufficient-examples bypass skipped delta range validation.
    assert!(handle_op(
        "streaming",
        &json!({"examples":[{"label":1,"features":{"f":1}}],"delta":2})
    )
    .is_err());
    assert!(handle_op("streaming", &json!({"examples":[],"delta":0})).is_err());
    // Feature identity unbounded / control characters accepted.
    let long = "f".repeat(5000);
    let ex = json!([{"label":0,"features":{long.clone():0}},{"label":1,"features":{long:1}}]);
    assert!(handle_op("streaming", &json!({"examples":ex})).is_err());
    let ex = json!([{"label":0,"features":{"a\u{1}b":0}},{"label":1,"features":{"a\u{1}b":1}}]);
    assert!(handle_op("streaming", &json!({"examples":ex})).is_err());
}
#[test]
fn overflow_fallback79() {
    // r^2 overflowed although epsilon = r*sqrt(ln2/2) is finite.
    let v = handle_op("bound", &json!({"r":1e200,"delta":0.5,"n":1})).unwrap();
    let eps = v["epsilon"].as_f64().unwrap();
    assert!((eps / 1e200 - (0.5f64.ln().abs() / 2.0).sqrt()).abs() < 1e-12);
    // Gini total overflowed although equal values give exactly 0.
    let v = handle_op("gini_coefficient", &json!({"values":[1e308,1e308]})).unwrap();
    assert_eq!(v["gini_coefficient"], json!(0.0));
    let v = handle_op("gini_coefficient", &json!({"values":[0.0,1e308]})).unwrap();
    assert!((v["gini_coefficient"].as_f64().unwrap() - 0.5).abs() < 1e-12);
}
#[test]
fn guard_property79() {
    // Bound shrinks with n; gini coefficient stays in [0,1].
    let e = |n: u64| {
        handle_op("bound", &json!({"r":0.5,"delta":0.01,"n":n})).unwrap()["epsilon"]
            .as_f64()
            .unwrap()
    };
    assert!(e(100) < e(10) && e(10) < e(1));
    for vals in [vec![1.0, 2.0, 3.0], vec![0.0, 0.0, 5.0], vec![7.0]] {
        let g = handle_op("gini_coefficient", &json!({"values":vals})).unwrap()["gini_coefficient"]
            .as_f64()
            .unwrap();
        assert!((0.0..=1.0).contains(&g), "{g}");
    }
}
