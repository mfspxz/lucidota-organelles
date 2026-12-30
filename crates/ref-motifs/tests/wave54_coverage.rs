use ref_motifs::handle_op;
use serde_json::json;

fn g(n: u64, edges: serde_json::Value) -> serde_json::Value {
    json!({"n": n, "edges": edges})
}

#[test]
fn valid_semantics_preserved() {
    // Duplicate/reversed edges dedup (pre-existing semantics).
    let r = handle_op("triangle", &g(3, json!([[0, 1], [1, 0], [1, 2], [2, 0]]))).unwrap();
    assert_eq!(r["count"], 1);
    let mut inp = g(3, json!([[0, 1], [1, 2]]));
    inp["sample_cap"] = json!(0);
    let r = handle_op("triangle", &inp).unwrap();
    assert_eq!(r["count"], 0);
}

#[test]
fn unknown_fields_and_op_checked_first() {
    let mut inp = g(2, json!([[0, 1]]));
    inp["directed"] = json!(true);
    assert!(handle_op("triangle", &inp).is_err());
    let mut inp = g(2, json!([[0, 1]]));
    inp["top_n"] = json!(1);
    assert!(handle_op("triangle", &inp).is_err());
    // Unknown op must be not_found even when the graph is malformed.
    assert_eq!(
        handle_op("nope", &g(2, json!([[0, 9]]))).unwrap_err().code,
        "not_found"
    );
    for bad in [json!("x"), json!([1]), json!(null)] {
        assert!(handle_op("triangle", &bad).is_err(), "{bad}");
    }
}

#[test]
fn graph_mistypes_rejected_not_wrapped_or_dropped() {
    assert!(handle_op("triangle", &g(2, json!([[0, 1, 256]]))).is_err());
    assert!(handle_op("triangle", &g(2, json!([[0, 1, "imports"]]))).is_err());
    assert!(handle_op("triangle", &g(2, json!([[0, 1, -1]]))).is_err());
    assert!(handle_op("triangle", &g(2, json!([[0, 0]]))).is_err());
    let mut inp = g(2, json!([]));
    inp["node_types"] = json!([0]);
    assert!(handle_op("triangle", &inp).is_err());
    let mut inp = g(2, json!([]));
    inp["node_types"] = json!([0, 256]);
    assert!(handle_op("triangle", &inp).is_err());
    let mut inp = g(2, json!([]));
    inp["node_types"] = json!("x");
    assert!(handle_op("triangle", &inp).is_err());
    for ids in [
        json!(["a", "a"]),
        json!([" a", "a"]),
        json!(["", "b"]),
        json!(["a", 7]),
    ] {
        let mut inp = g(2, json!([]));
        inp["node_ids"] = ids;
        assert!(handle_op("triangle", &inp).is_err());
    }
    for names in [
        json!(["code", "code"]),
        json!([" code"]),
        json!([]),
        json!([7]),
    ] {
        let mut inp = g(2, json!([]));
        inp["type_names"] = names;
        assert!(handle_op("triangle", &inp).is_err());
    }
    let mut inp = g(2, json!([]));
    inp["node_types"] = json!([0, 5]);
    inp["type_names"] = json!(["code", "doc"]);
    assert!(handle_op("triangle", &inp).is_err());
}

#[test]
fn cap_fields_mistyped_or_unbounded_rejected() {
    for bad in [json!("20"), json!(1.5), json!(null), json!(-1)] {
        let mut inp = g(2, json!([[0, 1]]));
        inp["sample_cap"] = bad.clone();
        assert!(handle_op("triangle", &inp).is_err(), "{bad}");
        let mut inp = g(2, json!([[0, 1]]));
        inp["top_n"] = bad;
        assert!(handle_op("broker_stats", &inp).is_err());
    }
    let mut inp = g(2, json!([[0, 1]]));
    inp["sample_cap"] = json!(10001);
    assert!(handle_op("triangle", &inp).is_err());
    let mut inp = g(2, json!([[0, 1]]));
    inp["top_n"] = json!(10001);
    assert!(handle_op("broker_stats", &inp).is_err());
}

fn time_window_input(kind_a: &str, kind_b: &str, t_a: i64, t_b: i64) -> serde_json::Value {
    // folder=0, docs=1,2; listed_in pred=1.
    json!({"n": 3, "edges": [[1, 0, 1], [2, 0, 1]],
           "node_types": [0, 1, 1], "type_names": ["folder", "document"],
           "node_ids": ["f", "da", "db"],
           "timestamps": [[1, kind_a, t_a], [2, kind_b, t_b]]})
}

#[test]
fn time_window_only_provider_kinds_count() {
    let r = handle_op(
        "time_window",
        &time_window_input("provider_mtime", "provider_mtime", 1000, 2000),
    )
    .unwrap();
    assert_eq!(r["pairs_within_window"], 1);
    assert_eq!(r["doc_nodes_with_timestamp"], 2);
    // Non-provider kinds (index-operation time) must not count: the
    // module comment promises provider_-only, the code took any kind.
    let r = handle_op(
        "time_window",
        &time_window_input("index_op", "index_op", 1000, 2000),
    )
    .unwrap();
    assert_eq!(r["pairs_within_window"], 0);
    assert_eq!(r["doc_nodes_with_timestamp"], 0);
    // Mistyped/blank kind rejected, not silently "".
    let mut inp = time_window_input("provider_mtime", "provider_mtime", 1000, 2000);
    inp["timestamps"][0][1] = json!(7);
    assert!(handle_op("time_window", &inp).is_err());
    let inp = time_window_input(" ", "provider_mtime", 1000, 2000);
    assert!(handle_op("time_window", &inp).is_err());
    // Extreme epochs: dt subtraction overflowed i64.
    assert!(handle_op(
        "time_window",
        &time_window_input("provider_mtime", "provider_mtime", i64::MIN, i64::MAX)
    )
    .is_err());
}

#[test]
fn unbounded_inputs_capped() {
    let edges: Vec<_> = (0..1_000_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op("triangle", &g(2, json!(edges))).is_err());
    let mut inp = time_window_input("provider_mtime", "provider_mtime", 1000, 2000);
    inp["timestamps"] = json!((0..100_001)
        .map(|_| json!([1, "provider_mtime", 1000]))
        .collect::<Vec<_>>());
    assert!(handle_op("time_window", &inp).is_err());
}
