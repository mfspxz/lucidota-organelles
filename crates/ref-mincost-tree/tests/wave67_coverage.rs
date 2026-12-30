//! Wave67: closed schemas, padded node names, path_weight first, exact coords.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_mincost_tree::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let l = handle_op("length", &json!({"a":[0,0],"b":[3,4]})).unwrap();
    assert_eq!(l["length"], json!(5.0));
    let t = handle_op(
        "tree_cost",
        &json!({"nodes":{"a":[0,0],"b":[3,4]},
        "edges":[["a","b"]],"root":"a"}),
    )
    .unwrap();
    assert_eq!(t["material"], json!(5.0));
    assert_eq!(t["path_sum"], json!(5.0));
    assert_eq!(t["cost"], json!(6.0));
}
#[test]
fn schema_closed_optionals_declared() {
    let want: [(&str, &[&str]); 2] = [
        ("length", &["a", "b"]),
        ("tree_cost", &["nodes", "edges", "root", "path_weight"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in want.iter().find(|(op, _)| *op == c.op).unwrap().1 {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn padded_node_name_rejected() {
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes":{" a":[0,0],"b":[1,0]},
        "edges":[[" a","b"]],"root":" a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes":{"a ":[0,0],"a":[1,0]},
        "edges":[["a ","a"]],"root":"a"})
    )
    .is_err());
}
#[test]
fn mistyped_path_weight_not_masked() {
    let e = handle_op("tree_cost", &json!({"nodes":"x","path_weight":"y"})).unwrap_err();
    assert!(e.message.contains("path_weight"), "{}", e.message);
}
#[test]
fn coordinates_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("length", &json!({"a":[big,0],"b":[9007199254740992u64,0]})).is_err());
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes":{"a":[big,0]},
        "edges":[],"root":"a"})
    )
    .is_err());
}
#[test]
fn guard_disconnected_duplicate_and_overflow() {
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes":
        {"a":[0,0],"b":[1,0],"c":[2,0],"d":[3,0]},
        "edges":[["a","b"],["b","c"],["c","a"]],"root":"a"})
    )
    .is_err());
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes":{"a":[0,0],"b":[1,0]},
        "edges":[["a","b"]],"root":"a","path_weight":-1})
    )
    .is_err());
    assert!(handle_op("length", &json!({"a":[1e308,0],"b":[-1e308,0]})).is_err());
}
