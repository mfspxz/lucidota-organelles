use ref_rank_fusion::{dedup_ranking, handle_op, rrf_fuse};
use serde_json::json;
#[test]
fn exact_scores_ties_and_k0() {
    let f = rrf_fuse(
        &[vec!["x".into(), "y".into()], vec!["y".into(), "z".into()]],
        60.0,
    );
    assert_eq!(f[0].0, "y");
    assert!((f[0].1 - (1.0 / 61.0 + 1.0 / 62.0)).abs() < 1e-15);
    assert!((f[1].1 - 1.0 / 61.0).abs() < 1e-15);
    assert!((f[2].1 - 1.0 / 62.0).abs() < 1e-15);
    // exact tie keeps first-seen order
    let t = rrf_fuse(
        &[vec!["a".into(), "b".into()], vec!["b".into(), "a".into()]],
        60.0,
    );
    assert_eq!(t[0].0, "a");
    assert_eq!(t[1].0, "b");
    assert_eq!(t[0].1, t[1].1);
    let z = rrf_fuse(&[vec!["a".into(), "b".into()]], 0.0);
    assert_eq!(z, vec![("a".to_string(), 1.0), ("b".to_string(), 0.5)]);
}
#[test]
fn defaults_and_empty_preserved() {
    // absent k defaults to 60
    let out = handle_op("rrf", &json!({"lists": [["x", "y"], ["y", "z"]]})).unwrap();
    assert_eq!(out["fused"][0]["id"], json!("y"));
    assert!((out["fused"][0]["score"].as_f64().unwrap() - (1.0 / 61.0 + 1.0 / 62.0)).abs() < 1e-15);
    assert_eq!(
        handle_op("rrf", &json!({"lists": []})).unwrap()["fused"],
        json!([])
    );
    assert_eq!(
        handle_op("rrf", &json!({"lists": [[], []]})).unwrap()["fused"],
        json!([])
    );
    // id absent from groups is its own group
    let d = handle_op("dedup", &json!({"ranking": ["a", "b", "a"], "groups": {}})).unwrap();
    assert_eq!(d["ranking"], json!(["a", "b"]));
    assert_eq!(
        dedup_ranking(&[], |id| id.to_string()),
        Vec::<String>::new()
    );
}
#[test]
fn mistyped_k_rejected_not_defaulted() {
    for k in [
        json!("60"),
        json!(true),
        json!(null),
        json!([60]),
        json!({"v": 60}),
    ] {
        assert!(
            handle_op("rrf", &json!({"lists": [["a"]], "k": k})).is_err(),
            "k={k}"
        );
    }
    assert!(handle_op("rrf", &json!({"lists": [["a"]], "k": -1})).is_err());
    assert!(handle_op("rrf", &json!({"lists": [["a"]], "k": 0})).is_ok());
}
#[test]
fn unbounded_inputs_rejected() {
    let big_list: Vec<String> = (0..100_001).map(|i| i.to_string()).collect();
    assert!(handle_op("rrf", &json!({"lists": [big_list]})).is_err());
    let many_lists: Vec<Vec<String>> = (0..10_001).map(|_| vec!["a".to_string()]).collect();
    assert!(handle_op("rrf", &json!({"lists": many_lists})).is_err());
    let long_id = "x".repeat(4097);
    assert!(handle_op("rrf", &json!({"lists": [[long_id]]})).is_err());
    let big_ranking: Vec<String> = (0..100_001).map(|i| i.to_string()).collect();
    assert!(handle_op("dedup", &json!({"ranking": big_ranking, "groups": {}})).is_err());
}
#[test]
fn mistyped_group_value_rejected() {
    for g in [json!(123), json!(true), json!(null), json!(["a"])] {
        assert!(
            handle_op(
                "dedup",
                &json!({"ranking": ["a1", "a2"], "groups": {"a1": g}})
            )
            .is_err(),
            "group={g}"
        );
    }
    let ok = handle_op(
        "dedup",
        &json!({"ranking": ["a1", "a2", "b1"], "groups": {"a1": "a", "a2": "a"}}),
    )
    .unwrap();
    assert_eq!(ok["ranking"], json!(["a1", "b1"]));
}
#[test]
fn direct_invalid_k_sanitized_finite() {
    let lists = vec![vec!["x".to_string(), "y".to_string()]];
    let base = rrf_fuse(&lists, 60.0);
    for k in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
        let f = rrf_fuse(&lists, k);
        assert!(f.iter().all(|(_, s)| s.is_finite()), "k={k} -> {f:?}");
        assert_eq!(f, base, "k={k}");
    }
    // unknown op is not_found even with malformed input
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
