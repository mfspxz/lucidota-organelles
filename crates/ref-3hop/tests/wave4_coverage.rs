// Wave4 thin-coverage: ref-3hop had 1 manifest test / 400 src LOC.
use ref_3hop::{
    auc_mann_whitney, bfs_distances, build_adj, handle_op, path_weight_l3_norm, undirected_pairs,
};
use serde_json::json;

#[test]
fn undirected_pairs_dedupes_reverse() {
    let p = undirected_pairs(&[(0, 1, 0), (1, 0, 0), (1, 2, 0)]);
    assert_eq!(p.len(), 2);
}
#[test]
fn bfs_distances_line_graph() {
    let adj = build_adj(4, &undirected_pairs(&[(0, 1, 0), (1, 2, 0), (2, 3, 0)]));
    assert_eq!(bfs_distances(&adj, 0, 3), vec![0, 1, 2, 3]);
    let d = bfs_distances(&adj, 0, 1);
    assert_eq!(d[0], 0);
    assert_eq!(d[1], 1);
    assert!(d[3] < 0 || d[3] > 1); // beyond depth: unreached sentinel
}
#[test]
fn auc_perfect_and_reversed() {
    assert!((auc_mann_whitney(&[0.9, 0.8], &[0.1, 0.2]) - 1.0).abs() < 1e-9);
    assert!((auc_mann_whitney(&[0.1, 0.2], &[0.9, 0.8]) - 0.0).abs() < 1e-9);
    assert!((auc_mann_whitney(&[0.5], &[0.5]) - 0.5).abs() < 1e-9);
}
#[test]
fn path_weight_decreases_with_degree() {
    assert!(path_weight_l3_norm(1, 1) > path_weight_l3_norm(10, 10));
    assert!(path_weight_l3_norm(2, 2) > 0.0);
}
#[test]
fn handle_op_unknown_rejected() {
    assert!(handle_op("nope", &json!({})).is_err());
}
