use ref_union_find::{cluster_pairs, connected_components, handle_op, UnionFind};
use serde_json::json;
#[test]
fn exact_cluster_and_components() {
    // threshold equality counts as used (>=)
    let (c, used) = cluster_pairs(4, &[(0, 1, 2.0), (2, 3, 1.999)], 2.0);
    assert_eq!(used, 1);
    assert_eq!(c, vec![vec![0, 1], vec![2], vec![3]]);
    // size-desc renumber, tie by first-seen component
    let r = connected_components(4, &[(2, 3)]);
    assert_eq!(r.comp, vec![1, 2, 0, 0]);
    assert_eq!(r.sizes, vec![2, 1, 1]);
    assert_eq!(r.n_singletons, 2);
    let out = handle_op("components", &json!({"n": 4, "edges": [[2, 3]]})).unwrap();
    assert_eq!(out["comp"], json!([1, 2, 0, 0]));
}
#[test]
fn zero_n_and_empty_preserved() {
    let out = handle_op("cluster", &json!({"n": 0, "pairs": [], "threshold": 0})).unwrap();
    assert_eq!(out["clusters"], json!([]));
    assert_eq!(out["pairs_used"], json!(0));
    let out = handle_op("components", &json!({"n": 0, "edges": []})).unwrap();
    assert_eq!(out["sizes"], json!([]));
    assert_eq!(out["n_singletons"], json!(0));
    let (c, used) = cluster_pairs(3, &[], 1.0);
    assert_eq!((c, used), (vec![vec![0], vec![1], vec![2]], 0));
    // self-pair used but merges nothing
    let (c, used) = cluster_pairs(2, &[(0, 0, 5.0)], 2.0);
    assert_eq!((c, used), (vec![vec![0], vec![1]], 1));
}
#[test]
fn unknown_op_and_mistyped_threshold() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    for t in [json!("2"), json!(true), json!(null)] {
        assert!(
            handle_op("cluster", &json!({"n": 2, "pairs": [], "threshold": t})).is_err(),
            "t={t}"
        );
    }
    assert!(handle_op("cluster", &json!({"n": 2, "pairs": []})).is_err());
}
#[test]
fn unbounded_pairs_and_edges_rejected() {
    let pairs: Vec<serde_json::Value> = (0..100_001).map(|_| json!([0, 1, 5.0])).collect();
    assert!(handle_op("cluster", &json!({"n": 2, "pairs": pairs, "threshold": 2})).is_err());
    let edges: Vec<Vec<u64>> = (0..100_001).map(|_| vec![0, 1]).collect();
    assert!(handle_op("components", &json!({"n": 2, "edges": edges})).is_err());
}
#[test]
fn direct_out_of_range_no_panic() {
    let (c, used) = cluster_pairs(3, &[(0, 9, 5.0), (0, 1, 5.0)], 2.0);
    assert_eq!((c, used), (vec![vec![0, 1], vec![2]], 1));
    let r = connected_components(3, &[(0, 9), (0, 1)]);
    assert_eq!(r.sizes, vec![2, 1]);
    let mut uf = UnionFind::new(3);
    uf.union(0, 99);
    uf.union(99, 98);
    assert_eq!(uf.find(99), 99);
    assert_eq!(uf.clusters(), vec![vec![0], vec![1], vec![2]]);
    uf.union(0, 1);
    assert_eq!(uf.find(0), uf.find(1));
}
#[test]
fn direct_nonfinite_threshold() {
    let pairs = [(0, 1, 5.0), (1, 2, -5.0)];
    let (c, used) = cluster_pairs(3, &pairs, f64::NAN);
    assert_eq!((c, used), (vec![vec![0], vec![1], vec![2]], 0));
    let (c, used) = cluster_pairs(3, &pairs, f64::NEG_INFINITY);
    assert_eq!((c, used), (vec![vec![0, 1, 2]], 2));
    let (_, used) = cluster_pairs(3, &pairs, f64::INFINITY);
    assert_eq!(used, 0);
    // NaN score never passes a finite threshold
    let (_, used) = cluster_pairs(3, &[(0, 1, f64::NAN)], 0.0);
    assert_eq!(used, 0);
}
