use ref_layer_view::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_and_op_rejected() {
    assert!(handle_op("canonical_id", &json!({"pairs": [], "extra": 1})).is_err());
    assert!(handle_op(
        "month_to_quarter",
        &json!({"month": "2026-01", "max": "2026-02"})
    )
    .is_err());
    assert!(handle_op(
        "month_range",
        &json!({"min": "2026-01", "max": "2026-02", "month": "2026-01"})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [], "edges": [], "pairs": []})
    )
    .is_err());
    assert!(handle_op("canonical_id", &json!([])).is_err());
    assert!(handle_op("derive_stats", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn canonical_key_identity_and_cap() {
    assert!(handle_op("canonical_id", &json!({"pairs": [[" a", "1"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [["a ", "1"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [[" ", "1"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [["", "1"]]})).is_err());
    let many: Vec<_> = (0..100_001)
        .map(|i| json!([format!("k{i}"), "v"]))
        .collect();
    assert!(handle_op("canonical_id", &json!({"pairs": many})).is_err());
    // Value is data: padding/empty preserved.
    let out = handle_op("canonical_id", &json!({"pairs": [["a", " 1 "], ["b", ""]]})).unwrap();
    assert_eq!(out["canonical"], json!("{\"a\":\" 1 \",\"b\":\"\"}"));
}

#[test]
fn derive_padded_identities_rejected() {
    for bad in [
        json!({"nodes": [{"id": " a"}], "edges": []}),
        json!({"nodes": [{"id": "a "}], "edges": []}),
        json!({"nodes": [{"id": "a", "type": " document"}], "edges": []}),
        json!({"nodes": [{"id": "a", "type": " "}], "edges": []}),
        json!({"nodes": [{"id": "a"}], "edges": [{"subject": " a", "object": "a", "predicate": "p"}]}),
        json!({"nodes": [{"id": "a"}], "edges": [{"subject": "a", "object": "a", "predicate": " p"}]}),
    ] {
        assert!(handle_op("derive_stats", &bad).is_err(), "{bad}");
    }
}

#[test]
fn derive_timestamp_type_validated() {
    for ts in [
        json!(false),
        json!(123),
        json!({}),
        json!([]),
        json!(" "),
        json!(" 2026"),
    ] {
        let bad = json!({"nodes": [{"id": "a"}],
            "edges": [{"subject": "a", "object": "a", "predicate": "p", "timestamp": ts}]});
        assert!(handle_op("derive_stats", &bad).is_err(), "{bad}");
    }
    let ok = handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}],
        "edges": [{"subject": "a", "object": "a", "predicate": "p", "timestamp": "2026-01-01"},
                  {"subject": "a", "object": "a", "predicate": "p", "timestamp": null},
                  {"subject": "a", "object": "a", "predicate": "p"}]}),
    )
    .unwrap();
    assert_eq!(ok["edges_with_timestamps"], json!(1));
}

#[test]
fn derive_caps() {
    let nodes: Vec<_> = (0..100_001)
        .map(|i| json!({"id": format!("n{i}")}))
        .collect();
    assert!(handle_op("derive_stats", &json!({"nodes": nodes, "edges": []})).is_err());
    let edges: Vec<_> = (0..100_001)
        .map(|_| json!({"subject": "a", "object": "a", "predicate": "p"}))
        .collect();
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}], "edges": edges})
    )
    .is_err());
}

#[test]
fn valid_semantics_preserved() {
    // Node/edge extra fields pass through (caller graph data); absent/null
    // type and non-entity type are not entity nodes; dangling counted.
    let out = handle_op(
        "derive_stats",
        &json!({
            "nodes": [{"id": "a", "type": "document", "label": " A "},
                      {"id": "b", "type": null}, {"id": "c"}],
            "edges": [{"subject": "a", "object": "ghost", "predicate": "knows", "weight": 2}]
        }),
    )
    .unwrap();
    assert_eq!(out["entity_nodes"], json!(1));
    assert_eq!(out["dangling_objects"], json!(1));
    assert_eq!(out["predicates"], json!({"knows": 1}));
    let q = handle_op("month_to_quarter", &json!({"month": "0001-02"})).unwrap();
    assert_eq!(q["quarter"], json!("0001-Q1"));
}
