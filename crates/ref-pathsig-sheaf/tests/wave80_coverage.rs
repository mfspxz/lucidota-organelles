use ref_pathsig_sheaf::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // Empty path preserved; absent beta defaults to 1.
    let v = handle_op("lead_lag", &json!({"path":[]})).unwrap();
    assert_eq!(v["path"], json!([]));
    let v = handle_op("energy", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert!(v["energy"].as_f64().unwrap().is_finite());
    // Genuine level1 overflow still rejected (pinned wave47).
    assert!(handle_op("signature", &json!({"path":[[-1e308],[1e308]]})).is_err());
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "energy" => &["xi", "M", "beta"],
            "lead_lag" | "signature" => &["path"],
            "hybrid_update" => &["section", "M", "path", "beta"],
            "update_restriction" => &["src_map", "dst_map", "section", "path"],
            "validate_restriction" => &["node_dims", "edge", "src_map", "dst_map"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo80() {
    let big = 9007199254740993u64;
    assert!(handle_op("energy", &json!({"xi":[big],"M":[[1]]})).is_err());
    assert!(handle_op("signature", &json!({"path":[[big]]})).is_err());
    assert!(handle_op("energy", &json!({"xi":[1],"M":[[1]],"beta":big})).is_err());
    let mut i = json!({"path":[[1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("signature", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_and_shape80() {
    // Mistyped optional beta masked by malformed xi.
    let e = handle_op("energy", &json!({"xi":"x","M":[[1]],"beta":"1"})).unwrap_err();
    assert!(e.message.contains("beta"), "{}", e.message);
    // Matrix element cap checked after converting every entry.
    let mut rows: Vec<serde_json::Value> = (0..101).map(|_| json!(vec![0; 1000])).collect();
    rows.push(json!(["x"]));
    let e = handle_op("signature", &json!({"path":rows})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
    // Zero-dimension restriction with empty maps wrongly rejected.
    let v = handle_op(
        "validate_restriction",
        &json!({"node_dims":[0,0],"edge":[0,1],
        "src_map":[],"dst_map":[]}),
    )
    .unwrap();
    assert_eq!(v["valid"], json!(true));
}
#[test]
fn overflow_fallback80() {
    // Dot terms inf + -inf = NaN although the score/energy are finite.
    let v = handle_op("energy", &json!({"xi":[2,2],"M":[[1e308,-1e308]]})).unwrap();
    assert!((v["energy"].as_f64().unwrap() - 4.0).abs() < 1e-12);
    assert_eq!(v["softmax"], json!([1.0]));
    // Level2 terms inf + -inf although the signature entry is 0.
    let v = handle_op(
        "signature",
        &json!({"path":[[0,0],[1e308,0],[1e308,2],[1e308,0]]}),
    )
    .unwrap();
    assert_eq!(v["signature_level2"][0][1], json!(0.0));
    assert_eq!(v["level2"][0][1], json!(0.0));
}
#[test]
fn guard_property80() {
    let v = handle_op("energy", &json!({"xi":[1,2],"M":[[1,0],[0,1],[1,1]]})).unwrap();
    let sm: Vec<f64> = serde_json::from_value(v["softmax"].clone()).unwrap();
    assert!((sm.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    let v = handle_op("signature", &json!({"path":[[0,0],[1,2],[3,2]]})).unwrap();
    assert_eq!(v["signature_level1"], json!([3.0, 2.0]));
}
