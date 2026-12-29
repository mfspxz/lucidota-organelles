use ref_kcore::{handle_op, k_core};
use serde_json::json;
#[test]
fn exact_cores_hist() {
    let k = k_core(5, &[(0, 1), (1, 2), (2, 0), (0, 3)]);
    assert_eq!(k.core, vec![2, 2, 2, 1, 0]);
    assert_eq!(k.max_core, 2);
    assert_eq!(k.hist, vec![(0, 1), (1, 1), (2, 3)]);
    let v = handle_op(
        "k_core",
        &json!({"n":4,"edges":[[0,1],[1,2],[2,3],[3,0],[0,2]]}),
    )
    .unwrap();
    assert_eq!(v["core"], json!([2, 2, 2, 2]));
    assert_eq!(v["max_core"], json!(2));
}
#[test]
fn clique_and_path() {
    let k = k_core(4, &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]);
    assert_eq!(k.core, vec![3, 3, 3, 3]);
    let k = k_core(4, &[(0, 1), (1, 2), (2, 3)]);
    assert_eq!(k.core, vec![1, 1, 1, 1]);
    let k = k_core(3, &[]);
    assert_eq!(k.core, vec![0, 0, 0]);
    assert_eq!(k.hist, vec![(0, 3)]);
}
#[test]
fn dup_and_selfloop_deduped() {
    let k = k_core(2, &[(0, 1), (1, 0), (0, 1), (0, 0), (1, 1)]);
    assert_eq!(k.core, vec![1, 1]);
}
#[test]
fn empty_graph_preserved() {
    let v = handle_op("k_core", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["core"], json!([]));
    assert_eq!(v["max_core"], json!(0));
    assert_eq!(v["hist"], json!([]));
}
#[test]
fn mistyped_and_range() {
    for bad in [
        json!({"n":-1,"edges":[]}),
        json!({"n":2.0,"edges":[]}),
        json!({"n":"2","edges":[]}),
        json!({"n":2}),
        json!({"n":2,"edges":[[0,2]]}),
        json!({"n":2,"edges":[[0]]}),
        json!({"n":2,"edges":[[0,1,0]]}),
        json!({"n":2,"edges":[[0,"1"]]}),
        json!({"n":1000001,"edges":[]}),
    ] {
        assert!(handle_op("k_core", &bad).is_err(), "{bad}");
    }
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn direct_out_of_range_no_panic_and_unbounded_edges() {
    let k = k_core(2, &[(0, 5), (0, 1)]);
    assert_eq!(k.core, vec![1, 1]);
    let edges: Vec<_> = (0..1_000_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op("k_core", &json!({"n":2,"edges":edges})).is_err());
}
