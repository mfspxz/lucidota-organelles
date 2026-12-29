use ref_layer_view::handle_op;
use serde_json::json;

#[test]
fn canonical_id_exact() {
    let out = handle_op("canonical_id", &json!({"pairs": [["b", "2"], ["a", "1"]]})).unwrap();
    assert_eq!(out["canonical"], json!("{\"a\":\"1\",\"b\":\"2\"}"));
    assert_eq!(
        out["id"],
        json!("21f76dfbfe6dfe21f762080ef484112cf2952974cef30741fd1931e1c6d92112")
    );
    let empty = handle_op("canonical_id", &json!({"pairs": []})).unwrap();
    assert_eq!(empty["canonical"], json!("{}"));
    assert_eq!(
        empty["id"],
        json!("44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a")
    );
}

#[test]
fn month_exact() {
    for (month, quarter) in [
        ("2026-01", "2026-Q1"),
        ("2026-04", "2026-Q2"),
        ("2026-09", "2026-Q3"),
        ("2026-12", "2026-Q4"),
    ] {
        let out = handle_op("month_to_quarter", &json!({"month": month})).unwrap();
        assert_eq!(out["quarter"], json!(quarter), "{month}");
    }
    let range = handle_op("month_range", &json!({"min": "2026-11", "max": "2027-02"})).unwrap();
    assert_eq!(
        range["months"],
        json!(["2026-11", "2026-12", "2027-01", "2027-02"])
    );
    let single = handle_op("month_range", &json!({"min": "2026-06", "max": "2026-06"})).unwrap();
    assert_eq!(single["months"], json!(["2026-06"]));
}

#[test]
fn derive_stats_exact() {
    let out = handle_op(
        "derive_stats",
        &json!({
            "nodes": [
                {"id": "a", "type": "document"},
                {"id": "b", "type": "message"},
                {"id": "c", "type": "person"}
            ],
            "edges": [
                {"subject": "a", "object": "b", "predicate": "knows", "timestamp": "2026"},
                {"subject": "a", "object": "ghost", "predicate": "knows"},
                {"subject": "ghost2", "object": "b", "predicate": "likes", "timestamp": null}
            ]
        }),
    )
    .unwrap();
    assert_eq!(out["edges_total"], json!(3));
    assert_eq!(out["edges_with_timestamps"], json!(1));
    assert_eq!(out["edges_uncovered"], json!(2));
    assert_eq!(out["entity_nodes"], json!(2));
    assert_eq!(out["dangling_subjects"], json!(1));
    assert_eq!(out["dangling_objects"], json!(1));
    assert_eq!(out["predicates"], json!({"knows": 2, "likes": 1}));
    assert_eq!(
        out["label"],
        json!("views-not-layers; callgraph-implied only")
    );
}

#[test]
fn canonical_malformed_rejected() {
    // Short pair used to panic on index; extra/non-string silently became "".
    assert!(handle_op("canonical_id", &json!({"pairs": [["a"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [["a", "1", "extra"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [["a", 1]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [[1, "x"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": [["a", "1"], ["a", "2"]]})).is_err());
    assert!(handle_op("canonical_id", &json!({"pairs": "a=1"})).is_err());
}

#[test]
fn month_malformed_rejected() {
    for month in [
        "2026-00",
        "2026-13",
        "2026-1",
        "abcd-01",
        "2026/01",
        "2026-01-01",
    ] {
        assert!(
            handle_op("month_to_quarter", &json!({"month": month})).is_err(),
            "{month}"
        );
    }
    assert!(handle_op("month_range", &json!({"min": "2027-01", "max": "2026-01"})).is_err());
    assert!(handle_op("month_range", &json!({"min": "2026-13", "max": "2027-01"})).is_err());
    assert!(handle_op("month_range", &json!({"min": "2026-01", "max": "x"})).is_err());
    // Guard used to silently truncate at 12000 months.
    assert!(handle_op("month_range", &json!({"min": "1000-01", "max": "3000-01"})).is_err());
}

#[test]
fn derive_malformed_rejected() {
    assert!(handle_op("derive_stats", &json!({"edges": []})).is_err());
    assert!(handle_op("derive_stats", &json!({"nodes": [], "edges": "x"})).is_err());
    assert!(handle_op("derive_stats", &json!({"nodes": [{}], "edges": []})).is_err());
    assert!(handle_op("derive_stats", &json!({"nodes": [{"id": ""}], "edges": []})).is_err());
    assert!(handle_op("derive_stats", &json!({"nodes": [{"id": 1}], "edges": []})).is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}, {"id": "a"}], "edges": []})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a", "type": 1}], "edges": []})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}],
                "edges": [{"object": "a", "predicate": "p"}]})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}],
                "edges": [{"subject": "a", "object": "a", "predicate": ""}]})
    )
    .is_err());
    assert!(handle_op(
        "derive_stats",
        &json!({"nodes": [{"id": "a"}],
                "edges": [{"subject": "a", "object": 2, "predicate": "p"}]})
    )
    .is_err());
}
