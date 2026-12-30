use ref_simrank::handle_op;
use serde_json::json;
fn g() -> serde_json::Value {
    json!({"edges":[{"from":"prof","to":"alice"},{"from":"prof","to":"bob"},
    {"from":"alice","to":"paper"},{"from":"bob","to":"paper"},{"from":"carol","to":"paper"}]})
}
#[test]
fn unknown_fields_rejected_all_ops() {
    let mut v = g();
    v["extra"] = json!(1);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["decayy"] = json!(0.5);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["node"] = json!("alice");
    v["k"] = json!(1);
    v["pairs"] = json!([]);
    assert!(handle_op("topk", &v).is_err());
    assert!(handle_op(
        "similarity",
        &json!({"edges":[{"from":"a","to":"b","w":1}]})
    )
    .is_err());
    let mut v = g();
    v["pairs"] = json!([{"a":"alice","b":"bob","extra":1}]);
    assert!(handle_op("similarity", &v).is_err());
}
#[test]
fn padded_blank_nodes_rejected() {
    assert!(handle_op("similarity", &json!({"edges":[{"from":" a","to":"b"}]})).is_err());
    assert!(handle_op("similarity", &json!({"edges":[{"from":"a","to":"b "}]})).is_err());
    let mut v = g();
    v["nodes"] = json!([" "]);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["pairs"] = json!([{"a":" alice","b":"bob"}]);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["node"] = json!(" alice");
    v["k"] = json!(1);
    assert!(handle_op("topk", &v).is_err());
}
#[test]
fn caps_rejected() {
    let edges: Vec<serde_json::Value> =
        (0..100_001).map(|_| json!({"from":"a","to":"b"})).collect();
    assert!(handle_op("similarity", &json!({"edges":edges})).is_err());
    let pairs: Vec<serde_json::Value> = (0..100_001)
        .map(|_| json!({"a":"alice","b":"bob"}))
        .collect();
    let mut v = g();
    v["pairs"] = json!(pairs);
    assert!(handle_op("similarity", &v).is_err());
    let nodes: Vec<String> = vec!["a".to_string(); 100_001];
    let mut v = g();
    v["nodes"] = json!(nodes);
    assert!(handle_op("similarity", &v).is_err());
    let long = "a".repeat(1_000_001);
    assert!(handle_op("similarity", &json!({"edges":[{"from":long,"to":"b"}]})).is_err());
}
#[test]
fn work_cap_rejected() {
    // Distinct edges E: per-iteration inner ops = E^2. E=3200 -> 10.24M > 10M.
    let mut edges = Vec::new();
    'outer: for i in 0..64 {
        for j in 0..64 {
            if i != j {
                edges.push(json!({"from":format!("n{i}"),"to":format!("n{j}")}));
                if edges.len() == 3200 {
                    break 'outer;
                }
            }
        }
    }
    assert!(handle_op(
        "similarity",
        &json!({"edges":edges,"decay":0.1,
        "pairs":[{"a":"n0","b":"n1"}]})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_nonobject_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("similarity", &json!([])).is_err());
    assert!(handle_op("topk", &json!("x")).is_err());
}
#[test]
fn defaults_preserved() {
    let o = handle_op("similarity", &g()).unwrap();
    assert_eq!(o["decay"], json!(0.8));
    assert_eq!(o["pairs"].as_array().unwrap().len(), 10); // all pairs of 5
                                                          // Duplicate edges deduped (graph semantics preserved).
    let mut v = g();
    v["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"prof","to":"alice"}));
    assert_eq!(handle_op("similarity", &v).unwrap()["pairs"], o["pairs"]);
    // k beyond node count truncates; empty pairs = empty rows; self = 1.
    let mut v = g();
    v["node"] = json!("alice");
    v["k"] = json!(999);
    assert_eq!(
        handle_op("topk", &v).unwrap()["topk"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let mut v = g();
    v["pairs"] = json!([]);
    assert_eq!(handle_op("similarity", &v).unwrap()["pairs"], json!([]));
    let mut v = g();
    v["pairs"] = json!([{"a":"prof","b":"prof"}]);
    assert_eq!(
        handle_op("similarity", &v).unwrap()["pairs"][0]["similarity"],
        json!(1.0)
    );
}
