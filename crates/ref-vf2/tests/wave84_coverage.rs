use ref_vf2::{handle_op, manifest, vf2_match, Graph, NodeMeta, Pattern, PatternNode};
use serde_json::json;
fn tri() -> serde_json::Value {
    json!({"n":4,"edges":[[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]],"pattern":{"nodes":[{},{},{}],"edges":[[0,1],[1,2],[0,2]],"monotone":true}})
}
#[test]
fn valid_preserved() {
    assert_eq!(handle_op("match", &tri()).unwrap()["count"], json!(4));
}
#[test]
fn guard_duplicate_edges_dedup() {
    let mut i = tri();
    i["edges"] = json!([[0, 1], [1, 0], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]);
    assert_eq!(handle_op("match", &i).unwrap()["count"], json!(4));
}
#[test]
fn defect_schema_closed() {
    for c in manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}
#[test]
fn defect_echo_and_identity_control() {
    let k = "x".repeat(5000);
    let mut i = tri();
    i[k] = json!(1);
    assert!(handle_op("match", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"y".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let mut i = tri();
    i["node_ids"] = json!(["a\u{1}", "b", "c", "d"]);
    assert!(handle_op("match", &i).is_err());
    let mut i = tri();
    i["type_names"] = json!(["t".repeat(5000)]);
    assert!(handle_op("match", &i).is_err());
}
#[test]
fn defect_direct_api_total() {
    let g = Graph {
        nodes: vec![NodeMeta {
            id: "0".into(),
            graph: 0,
            type_id: 0,
            status: String::new(),
        }],
        type_names: vec!["?".into()],
        edges: vec![],
        und_simple: vec![vec![]],
        und_typed: vec![vec![]],
    };
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
    let p = Pattern {
        nodes: vec![PatternNode {
            types: None,
            min_degree: None,
        }],
        edges: vec![(0, 99, None)],
        non_edges: vec![],
        monotone: false,
    };
    let r = vf2_match(&g, &p, 0, 0);
    assert_eq!(r.count, 0);
}
#[test]
fn defect_caps_validated_first() {
    let mut i = tri();
    i["edges"] = json!("bad");
    i["cap"] = json!("x");
    let e = handle_op("match", &i).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
