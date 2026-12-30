use ref_pagerank::{handle_op, pagerank, top_k};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op("pagerank", &json!({"n":2,"edges":[[0,1]]})).unwrap();
    assert_eq!(out["top_k"][0]["node"], json!(1));
    // self-loop is legitimate directed-graph semantics
    assert!(handle_op("pagerank", &json!({"n":2,"edges":[[0,0],[0,1]]})).is_ok());
    // duplicate seeds via handle preserved (pre-existing)
    assert!(handle_op("ppr", &json!({"n":2,"edges":[[0,1]],"seeds":[1,1]})).is_ok());
    // direct duplicate-edge dedup preserved
    assert_eq!(
        pagerank(2, &[(0, 1), (0, 1)]).scores,
        pagerank(2, &[(0, 1)]).scores
    );
}
#[test]
fn unknown_and_cross_fields_rejected() {
    for (op, bad) in [
        ("pagerank", json!({"n":2,"edges":[[0,1]],"seeds":[1]})),
        ("pagerank", json!({"n":2,"edges":[[0,1]],"damping":0.5})),
        (
            "pagerank",
            json!({"n":2,"edges":[[0,1]],"teleport":[0.5,0.5]}),
        ),
        (
            "ppr",
            json!({"n":2,"edges":[[0,1]],"seeds":[1],"damping":0.5}),
        ),
        ("ppr", json!({"n":2,"edges":[[0,1]],"seeds":[1],"top_k":5})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn typo_fields_rejected() {
    for (op, bad) in [
        ("pagerank", json!({"n":2,"edges":[[0,1]],"dampening":0.85})),
        ("ppr", json!({"n":2,"edges":[[0,1]],"seed":[1]})),
        ("pagerank", json!({"n":2,"edges":[[0,1]],"N":2})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn duplicate_directed_edge_rejected_via_handle() {
    assert!(handle_op("pagerank", &json!({"n":2,"edges":[[0,1],[0,1]]})).is_err());
    assert!(handle_op(
        "ppr",
        &json!({"n":3,"edges":[[0,1],[1,2],[0,1]],"seeds":[0]})
    )
    .is_err());
    // reverse edge is a different directed edge, valid
    assert!(handle_op("pagerank", &json!({"n":2,"edges":[[0,1],[1,0]]})).is_ok());
}
#[test]
fn direct_top_k_nonfinite_scores_sanitized() {
    let t = top_k(&[f64::NAN, 0.5, f64::INFINITY], 3);
    assert!(t.iter().all(|(_, s)| s.is_finite()), "{t:?}");
    assert_eq!(t[0].0, 1, "finite highest must rank first: {t:?}");
}
#[test]
fn direct_top_k_negative_zero_and_nan_order() {
    let t = top_k(&[-0.0, f64::NAN], 2);
    assert!(
        t.iter()
            .all(|(_, s)| s.is_finite() && !s.is_sign_negative()),
        "{t:?}"
    );
}
