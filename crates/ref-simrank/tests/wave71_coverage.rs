//! Wave71: closed schemas, identity bound, validation order, duplicate nodes.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_simrank::{handle_op, manifest};
use serde_json::json;
fn g() -> serde_json::Value {
    json!({"edges":[{"from":"prof","to":"alice"},{"from":"prof","to":"bob"},{"from":"alice","to":"paper"},{"from":"bob","to":"paper"}]})
}
#[test]
fn valid_semantics_preserved() {
    let mut v = g();
    v["pairs"] = json!([{"a":"alice","b":"bob"}]);
    let o = handle_op("similarity", &v).unwrap();
    assert!((o["pairs"][0]["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-9);
    assert_eq!(o["decay"], 0.8);
    let mut v = g();
    v["node"] = json!("alice");
    v["k"] = json!(1);
    assert_eq!(handle_op("topk", &v).unwrap()["topk"][0]["node"], "bob");
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in ["nodes", "decay", "pairs"] {
        assert!(
            m.contracts[0].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
    for f in ["nodes", "decay", "node", "k"] {
        assert!(
            m.contracts[1].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn node_identity_bounded_error_bounded() {
    let long = "x".repeat(4097);
    assert!(handle_op("similarity", &json!({"edges":[{"from":long,"to":"b"}]})).is_err());
    let mut v = g();
    v["nodes"] = json!([long.clone()]);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["pairs"] = json!([{"a":long,"b":"bob"}]);
    let e = handle_op("similarity", &v).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn mistyped_fields_not_masked_by_edges() {
    let e = handle_op("similarity", &json!({"decay":"x"})).unwrap_err();
    assert!(e.message.contains("decay"), "{}", e.message);
    let e = handle_op("similarity", &json!({"pairs":"x"})).unwrap_err();
    assert!(e.message.contains("pairs"), "{}", e.message);
    let e = handle_op("topk", &json!({"k":"x"})).unwrap_err();
    assert!(e.message.contains("k"), "{}", e.message);
    let e = handle_op("topk", &json!({"node":7,"k":1})).unwrap_err();
    assert!(e.message.contains("node"), "{}", e.message);
    let e = handle_op("similarity", &json!({"nodes":"x"})).unwrap_err();
    assert!(e.message.contains("nodes"), "{}", e.message);
}
#[test]
fn duplicate_declared_nodes_rejected() {
    let mut v = g();
    v["nodes"] = json!(["alice", "alice"]);
    assert!(handle_op("similarity", &v).is_err());
    let mut v = g();
    v["nodes"] = json!(["alice", "isolated"]);
    assert!(handle_op("similarity", &v).is_ok());
}
#[test]
fn guard_symmetry_bounded_converged() {
    let mut v = g();
    v["pairs"] =
        json!([{"a":"alice","b":"paper"},{"a":"paper","b":"alice"},{"a":"alice","b":"alice"}]);
    let o = handle_op("similarity", &v).unwrap();
    assert_eq!(o["pairs"][0]["similarity"], o["pairs"][1]["similarity"]);
    assert_eq!(o["pairs"][2]["similarity"], 1.0);
    assert_eq!(o["converged"], true);
}
