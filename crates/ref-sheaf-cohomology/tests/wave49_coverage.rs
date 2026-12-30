use ref_sheaf_cohomology::handle_op;
use serde_json::json;
fn custom() -> serde_json::Value {
    json!({"nodes":["a","b"],"node_dims":{"a":1,"b":1},"edges":[["a","b"]],
        "restrictions":[{"edge":["a","b"],"src_map":[[1]],"dst_map":[[1]]}]})
}
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("coboundary", &custom()).unwrap();
    assert_eq!(v["delta"], json!([[-1.0, 1.0]]));
    // Missing section defaults to zero (pre-existing).
    let mut input = custom();
    input["sections"] = json!({"a":[2]});
    let v = handle_op("residual", &input).unwrap();
    assert_eq!(v["residual"], json!([-2.0]));
    let v = handle_op("identity", &json!({"dim":0,"adj":{"a":[]}})).unwrap();
    assert_eq!(v["delta"], json!([]));
}
#[test]
fn unknown_fields_and_unknown_op() {
    let mut input = custom();
    input["bogus"] = json!(1);
    assert!(handle_op("coboundary", &input).is_err());
    let mut input = custom();
    input["restrictions"][0]["bogus"] = json!(1);
    assert!(handle_op("coboundary", &input).is_err());
    let mut input = custom();
    input["sections"] = json!({"a":[0],"b":[0],"zzz":[0]});
    assert!(
        handle_op("residual", &input).is_err(),
        "unknown section node ignored"
    );
    assert!(handle_op("coboundary", &json!([1])).is_err(), "non-object");
    assert_eq!(
        handle_op("coboundaryy", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn duplicate_blank_padded_and_self_loop_identities() {
    let mut input = custom();
    input["nodes"] = json!(["a", "a", "b"]);
    assert!(handle_op("coboundary", &input).is_err(), "duplicate node");
    let mut input = custom();
    input["nodes"] = json!([" a", "b"]);
    input["node_dims"] = json!({" a":1,"b":1});
    assert!(handle_op("coboundary", &input).is_err(), "padded node");
    let mut input = custom();
    input["edges"] = json!([["a", "b"], ["a", "b"]]);
    assert!(
        handle_op("coboundary", &input).is_err(),
        "duplicate edge overwrote offset"
    );
    let mut input = custom();
    input["edges"] = json!([["a", "a"]]);
    input["restrictions"] = json!([{"edge":["a","a"],"src_map":[[1]],"dst_map":[[1]]}]);
    assert!(handle_op("coboundary", &input).is_err(), "self-loop");
    let mut input = custom();
    input["restrictions"] = json!([
        {"edge":["a","b"],"src_map":[[1]],"dst_map":[[1]]},
        {"edge":["a","b"],"src_map":[[2]],"dst_map":[[2]]}]);
    assert!(
        handle_op("coboundary", &input).is_err(),
        "duplicate restriction overwrote"
    );
    let mut input = custom();
    input["restrictions"] = json!([
        {"edge":["a","b"],"src_map":[[1]],"dst_map":[[1]]},
        {"edge":["b","a"],"src_map":[[9]],"dst_map":[[9]]}]);
    assert!(
        handle_op("coboundary", &input).is_err(),
        "reversed duplicate restriction"
    );
    assert!(handle_op("identity", &json!({"dim":1,"adj":{"a":["a"]}})).is_err());
}
#[test]
fn sections_and_tol_strictly_validated() {
    // Non-object sections silently became all-zero sections.
    let mut input = custom();
    input["sections"] = json!("x");
    assert!(handle_op("residual", &input).is_err());
    let mut input = custom();
    input["sections"] = json!({"a":[0],"b":[0]});
    input["tol"] = json!(-1);
    assert!(
        handle_op("inconsistency", &input).is_err(),
        "negative tol flags zero norms"
    );
    // Mistyped node_dims silently ignored -> vacuous empty sheaf.
    assert!(handle_op(
        "coboundary",
        &json!({"node_dims":"x","edges":[],"restrictions":[]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_and_work_capped() {
    let mut input = custom();
    input["edges"] = json!(vec![json!(["a", "b"]); 100_001]);
    assert!(handle_op("coboundary", &input).is_err());
    let mut input = custom();
    input["nodes"] = json!(vec!["a"; 100_001]);
    assert!(handle_op("coboundary", &input).is_err());
    // Restriction matrix elements unbounded (400x400).
    let src = vec![vec![0.0; 400]; 400];
    let dst = vec![vec![0.0]; 400];
    assert!(handle_op(
        "coboundary",
        &json!({"nodes":["a","b"],
        "node_dims":{"a":400,"b":1},"edges":[["a","b"]],
        "restrictions":[{"edge":["a","b"],"src_map":src,"dst_map":dst}]})
    )
    .is_err());
    // Total stalk dimension unbounded across nodes.
    assert!(handle_op(
        "coboundary",
        &json!({"nodes":["a","b"],
        "node_dims":{"a":60000,"b":60000},"edges":[["a","b"]],
        "restrictions":[{"edge":["a","b"],
            "src_map":[vec![0.0;60000]],"dst_map":[vec![0.0;60000]]}]})
    )
    .is_err());
}
#[test]
fn overflow_not_null_and_negative_zero_normalized() {
    let mut input = custom();
    input["restrictions"][0]["dst_map"] = json!([[1e308]]);
    input["sections"] = json!({"a":[0],"b":[1e308]});
    assert!(handle_op("residual", &input).is_err());
    let mut input = custom();
    input["sections"] = json!({"a":[0],"b":[1e200]});
    assert!(
        handle_op("inconsistency", &input).is_err(),
        "global dot overflow -> null"
    );
    let mut input = custom();
    input["restrictions"][0]["src_map"] = json!([[0]]);
    let v = handle_op("coboundary", &input).unwrap();
    assert_eq!(
        v["delta"][0][0].as_f64().unwrap().signum(),
        1.0,
        "-0.0 entry"
    );
}
