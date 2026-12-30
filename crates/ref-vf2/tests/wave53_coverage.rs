use ref_vf2::handle_op;
use serde_json::json;
fn tri() -> serde_json::Value {
    json!({"n":4,"edges":[[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]],
 "pattern":{"nodes":[{},{},{}],"edges":[[0,1],[1,2],[0,2]],"monotone":true}})
}

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("match", &tri()).unwrap();
    assert_eq!(r["count"], json!(4));
    // Duplicate target edges dedup (simple-graph semantics preserved).
    let mut inp = tri();
    inp["edges"] = json!([[0, 1], [1, 0], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]);
    let r = handle_op("match", &inp).unwrap();
    assert_eq!(r["count"], json!(4));
    // Absent cap/sample_cap defaults preserved.
    assert_eq!(r["truncated"], json!(false));
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    let mut inp = tri();
    inp["caps"] = json!(5);
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["pattern"]["monotones"] = json!(true);
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["pattern"]["nodes"][0] = json!({"type": [1]});
    assert!(handle_op("match", &inp).is_err());
    assert!(handle_op("match", &json!([1, 2])).is_err());
}

#[test]
fn graph_metadata_mistypes_not_defaulted() {
    let with = |patch: serde_json::Value| {
        let mut inp = tri();
        for (k, v) in patch.as_object().unwrap() {
            inp[k] = v.clone();
        }
        handle_op("match", &inp)
    };
    // node_types: mistyped container/elements, length mismatch, >255 wrap.
    assert!(with(json!({"node_types": "x"})).is_err());
    assert!(with(json!({"node_types": [0, 0, "x", 0]})).is_err());
    assert!(with(json!({"node_types": [0, 0]})).is_err());
    assert!(with(json!({"node_types": [0, 0, 0, 0, 0]})).is_err());
    assert!(with(json!({"node_types": [256, 0, 0, 0]})).is_err());
    // node_ids: duplicates, padded, blank, mistyped, length mismatch.
    assert!(with(json!({"node_ids": ["a", "a", "b", "c"]})).is_err());
    assert!(with(json!({"node_ids": [" a", "b", "c", "d"]})).is_err());
    assert!(with(json!({"node_ids": ["", "b", "c", "d"]})).is_err());
    assert!(with(json!({"node_ids": [1, "b", "c", "d"]})).is_err());
    assert!(with(json!({"node_ids": ["a", "b"]})).is_err());
    // type_names mistyped elements silently became "?".
    assert!(with(json!({"type_names": [7]})).is_err());
    assert!(with(json!({"type_names": "x"})).is_err());
    // Edge predicate mistyped / >255 wrapped to a valid predicate.
    assert!(with(json!({"edges": [[0, 1, "x"], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]})).is_err());
    assert!(with(json!({"edges": [[0, 1, 256], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]})).is_err());
    // Self-loop silently dropped (changed degree semantics).
    assert!(
        with(json!({"edges": [[0, 0], [0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]})).is_err()
    );
}

#[test]
fn pattern_malformed_not_dropped_or_panicking() {
    let with_pat = |pat: serde_json::Value| {
        let mut inp = tri();
        inp["pattern"] = pat;
        handle_op("match", &inp)
    };
    // Malformed pattern edges were filter_map-dropped; length-1 panicked.
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0, "x"]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0, 1, 2, 3]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "edges": "x"})).is_err());
    // Predicate mistyped silently became "any predicate"; >255 wrapped.
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0, 1, "x"]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0, 1, 256]]})).is_err());
    // Self-edge pattern silently ignored though target has no self-loops.
    assert!(with_pat(json!({"nodes": [{}], "edges": [[0, 0]]})).is_err());
    // Duplicate pattern edges / non-edges; edge+non-edge conflict.
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0,1],[1,0]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "non_edges": [[0,1],[0,1]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "edges": [[0,1]], "non_edges": [[1,0]]})).is_err());
    assert!(with_pat(json!({"nodes": [{},{}], "non_edges": [[0]]})).is_err());
    // Node constraint mistypes fail-open to "any".
    assert!(with_pat(json!({"nodes": [{"types": "x"}]})).is_err());
    assert!(with_pat(json!({"nodes": [{"types": [256]}]})).is_err());
    assert!(with_pat(json!({"nodes": [{"types": [1, 1]}]})).is_err());
    assert!(with_pat(json!({"nodes": [{"min_degree": "2"}]})).is_err());
    assert!(with_pat(json!({"nodes": [{"min_degree": -1}]})).is_err());
    assert!(with_pat(json!({"nodes": [{}], "monotone": "yes"})).is_err());
    assert!(with_pat(json!({"nodes": ["x"]})).is_err());
}

#[test]
fn cap_semantics_and_mistypes() {
    // cap=0 returned count=1 (exceeding the cap) with truncated=true.
    let mut inp = tri();
    inp["cap"] = json!(0);
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["cap"] = json!("5");
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["sample_cap"] = json!("2");
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["cap"] = json!(1000001);
    assert!(handle_op("match", &inp).is_err());
    let mut inp = tri();
    inp["sample_cap"] = json!(10001);
    assert!(handle_op("match", &inp).is_err());
}

#[test]
fn unbounded_inputs_capped() {
    // n above cap (was 1_000_000 with exponential pattern search).
    let inp = json!({"n": 100001, "edges": [], "pattern": {"nodes": [{}]}});
    assert!(handle_op("match", &inp).is_err());
    // Pattern edges above the 16-node complete-graph bound.
    let edges: Vec<_> = (0..121).map(|_| json!([0, 1])).collect();
    let inp = json!({"n": 2, "edges": [[0,1]],
                     "pattern": {"nodes": [{},{}], "edges": edges}});
    assert!(handle_op("match", &inp).is_err());
}
