use ref_sheaf_cohomology::handle_op;
use serde_json::json;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn identity_triangle_delta_exact() {
    let v = handle_op(
        "identity",
        &json!({"dim":1,
        "adj":{"a":["b","c"],"b":["a","c"],"c":["a","b"]}}),
    )
    .unwrap();
    assert_eq!(v["edges"], json!([["a", "b"], ["a", "c"], ["b", "c"]]));
    assert_eq!(
        v["delta"],
        json!([[-1.0, 1.0, 0.0], [-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]])
    );
}

#[test]
fn identity_dim2_path_delta_exact() {
    let v = handle_op(
        "identity",
        &json!({"dim":2,
        "adj":{"a":["b"],"b":["a"]}}),
    )
    .unwrap();
    assert_eq!(
        v["delta"],
        json!([[-1.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 1.0]])
    );
}

fn custom() -> serde_json::Value {
    json!({"node_dims":{"a":2,"b":1},"edges":[["a","b"]],
           "restrictions":[{"edge":["a","b"],"src_map":[[1.0,0.0]],
                            "dst_map":[[2.0]]}]})
}

#[test]
fn coboundary_and_residual_custom_maps() {
    let v = handle_op("coboundary", &custom()).unwrap();
    assert_eq!(v["delta"], json!([[-1.0, 0.0, 2.0]]));
    let mut input = custom();
    input["sections"] = json!({"a":[3.0,4.0],"b":[2.0]});
    let v = handle_op("residual", &input).unwrap();
    assert_eq!(v["residual"], json!([1.0]));
    // Consistent section: -3 + 2*1.5 = 0; missing section defaults to zeros.
    input["sections"] = json!({"a":[3.0,4.0],"b":[1.5]});
    let v = handle_op("residual", &input).unwrap();
    assert_eq!(v["residual"], json!([0.0]));
}

#[test]
fn inconsistency_exact_and_sorted() {
    let input = json!({"node_dims":{"a":1,"b":1,"c":1},
        "edges":[["a","b"],["b","c"]],
        "restrictions":[
            {"edge":["a","b"],"src_map":[[1.0]],"dst_map":[[1.0]]},
            {"edge":["b","c"],"src_map":[[1.0]],"dst_map":[[1.0]]}],
        "sections":{"a":[0.0],"b":[1.0],"c":[3.0]}});
    let v = handle_op("inconsistency", &input).unwrap();
    assert_eq!(v["residual"], json!([1.0, 2.0]));
    close(v["global_inconsistency"].as_f64().unwrap(), 5.0);
    assert_eq!(v["inconsistent_edges"][0]["edge"], json!(["b", "c"]));
    close(v["inconsistent_edges"][0]["norm"].as_f64().unwrap(), 2.0);
    assert_eq!(v["inconsistent_edges"][1]["edge"], json!(["a", "b"]));
    let mut tol = input.clone();
    tol["tol"] = json!(10.0);
    let v = handle_op("inconsistency", &tol).unwrap();
    assert_eq!(v["inconsistent_edges"], json!([]));
}

#[test]
fn reversed_restriction_lookup() {
    // Edge (b,a) with restriction stored as (a,b): maps swap roles.
    let input = json!({"node_dims":{"a":1,"b":1},"edges":[["b","a"]],
        "restrictions":[{"edge":["a","b"],"src_map":[[1.0]],
                         "dst_map":[[2.0]]}]});
    let v = handle_op("coboundary", &input).unwrap();
    assert_eq!(v["delta"], json!([[1.0, -2.0]]));
}

#[test]
fn malformed_rejected_not_panic() {
    // Negative dim cast to huge usize (alloc panic/OOM).
    assert!(handle_op(
        "identity",
        &json!({"dim":-1,
        "adj":{"a":["b"],"b":["a"]}})
    )
    .is_err());
    let mut input = custom();
    input["node_dims"] = json!({"a":-2,"b":1});
    assert!(handle_op("coboundary", &input).is_err());
    // Edge naming a node absent from node_dims indexed dims[n] and panicked.
    let mut input = custom();
    input["edges"] = json!([["a", "zzz"]]);
    assert!(handle_op("coboundary", &input).is_err());
    // Restriction edge pair of length 1 panicked on pair[1].
    let mut input = custom();
    input["restrictions"] = json!([{"edge":["a"],"src_map":[[1.0,0.0]],
                                    "dst_map":[[2.0]]}]);
    assert!(handle_op("coboundary", &input).is_err());
    // Restriction map shape mismatch vs node dims panicked.
    let mut input = custom();
    input["restrictions"] = json!([{"edge":["a","b"],"src_map":[[1.0]],
                                    "dst_map":[[2.0]]}]);
    assert!(handle_op("coboundary", &input).is_err());
    // Section length mismatch silently truncated via zip.
    let mut input = custom();
    input["sections"] = json!({"a":[3.0],"b":[2.0]});
    assert!(handle_op("residual", &input).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
