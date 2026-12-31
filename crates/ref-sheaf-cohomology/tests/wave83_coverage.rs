use ref_sheaf_cohomology::{handle_op, manifest};
use serde_json::json;
fn custom() -> serde_json::Value {
    json!({"nodes":["a","b"],"node_dims":{"a":1,"b":1},
 "edges":[["a","b"]],"restrictions":[{"edge":["a","b"],"src_map":[[1.0]],"dst_map":[[1.0]]}]})
}
#[test]
fn valid_semantics_preserved83() {
    let v = handle_op("coboundary", &custom()).unwrap();
    assert_eq!(v["delta"], json!([[-1.0, 1.0]]));
    let mut i = custom();
    i["sections"] = json!({"a":[1.0],"b":[3.0]});
    let v = handle_op("residual", &i).unwrap();
    assert_eq!(v["residual"], json!([2.0]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let get = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    // sections defaults to zeros when absent; schema must not require it.
    assert!(!get("residual")["required"]
        .as_array()
        .unwrap()
        .contains(&json!("sections")));
    assert!(get("inconsistency")["properties"].get("tol").is_some());
    assert!(get("coboundary")["properties"].get("nodes").is_some());
    let mut i = custom();
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("coboundary", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let mut i = custom();
    i["sections"] = json!({"z".repeat(5000):[1.0]});
    assert!(handle_op("residual", &i).unwrap_err().message.len() < 200);
}
#[test]
fn identity_bounds_and_total_budget83() {
    let mut i = custom();
    i["nodes"] = json!(["a".repeat(5000), "b"]);
    assert!(handle_op("coboundary", &i).is_err());
    let mut i = custom();
    i["node_dims"] = json!({"a\u{1}b":1,"b":1});
    assert!(handle_op("coboundary", &i).is_err());
    assert!(handle_op(
        "identity",
        &json!({"dim":1,"adj":{"a":["b".repeat(5000)],"b":["a"]}})
    )
    .is_err());
    // Total identity chars unbudgeted.
    let mut dims = serde_json::Map::new();
    for k in 0..300 {
        dims.insert(format!("n{k:03}{}", "x".repeat(3996)), json!(1));
    }
    assert!(handle_op(
        "coboundary",
        &json!({"node_dims":dims,"edges":[],"restrictions":[]})
    )
    .is_err());
}
#[test]
fn validation_order_exact_integer_and_totals83() {
    let mut i = custom();
    i["edges"] = json!([["a"]]);
    i["sections"] = json!({});
    i["tol"] = "x".into();
    let e = handle_op("inconsistency", &i).unwrap_err();
    assert!(e.message.contains("tol"), "{}", e.message);
    let mut i = custom();
    i["sections"] = json!({"a":[9007199254740993i64],"b":[0]});
    assert!(handle_op("residual", &i).is_err());
    let mut i = custom();
    i["restrictions"][0]["src_map"] = json!([[9007199254740993i64]]);
    assert!(handle_op("coboundary", &i).is_err());
    // Total restriction elements across entries unbudgeted.
    let mut dims = serde_json::Map::new();
    let mut edges = Vec::new();
    let mut rests = Vec::new();
    for k in 0..12 {
        dims.insert(format!("a{k}"), json!(1000));
    }
    for k in 0..11 {
        edges.push(json!([format!("a{k}"), format!("a{}", k + 1)]));
        rests.push(json!({"edge":[format!("a{k}"),format!("a{}",k+1)],
   "src_map":vec![vec![0.0;1000];100],"dst_map":[[0.0]]}));
    }
    let e = handle_op(
        "coboundary",
        &json!({"node_dims":dims,"edges":edges,"restrictions":rests}),
    )
    .unwrap_err();
    assert!(e.message.contains("restrictions total"), "{}", e.message);
    // Total adjacency neighbour entries unbudgeted (dedup hides the work).
    let adj = json!({"a":vec!["b";60_000],"b":vec!["a";60_000],"c":vec!["a";60_000]});
    assert!(handle_op("identity", &json!({"dim":1,"adj":adj})).is_err());
}
#[test]
fn intermediate_overflow_cancellation83() {
    // Residual terms overflow individually, true residual is zero.
    let i = json!({"nodes":["a","b"],"node_dims":{"a":2,"b":1},"edges":[["a","b"]],
  "restrictions":[{"edge":["a","b"],"src_map":[[1e200,1e200]],"dst_map":[[0.0]]}],
  "sections":{"a":[1e200,-1e200],"b":[0.0]}});
    let v = handle_op("residual", &i).unwrap();
    assert_eq!(v["residual"], json!([0.0]));
    // Edge norm of 1e200 is finite; only the genuine global square overflows.
    let mut i = custom();
    i["sections"] = json!({"a":[0.0],"b":[1e200]});
    let e = handle_op("inconsistency", &i).unwrap_err();
    assert!(e.message.contains("global_inconsistency"), "{}", e.message);
}
#[test]
fn pinned_semantics_guard83() {
    let v = handle_op("residual", &custom()).unwrap();
    assert_eq!(v["residual"], json!([0.0]));
    let v = handle_op("identity", &json!({"dim":0,"adj":{"a":["b"],"b":["a"]}})).unwrap();
    assert_eq!(v["edges"], json!([["a", "b"]]));
    let mut i = custom();
    i["restrictions"] = json!([{"edge":["b","a"],"src_map":[[2.0]],"dst_map":[[3.0]]}]);
    let v = handle_op("coboundary", &i).unwrap();
    assert_eq!(v["delta"], json!([[-3.0, 2.0]]));
}
