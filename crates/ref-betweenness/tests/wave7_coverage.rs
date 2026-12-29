// Wave7 thin-coverage: ref-betweenness had 1 manifest test / 310 src LOC.
// Default epsilon=0.1 gives rk r >> n on these graphs, so every
// non-isolated node is a source and scores are exact undirected
// betweenness (Brandes sum scaled by candidates/take/2 = 1/2).
use ref_betweenness::{handle_op, predicate_name, rk_sample_size, Rng};
use serde_json::json;

fn scores(n: u64, edges: serde_json::Value) -> Vec<f64> {
    let out = handle_op("betweenness", &json!({"n": n, "edges": edges})).unwrap();
    out["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

#[test]
fn rk_sample_size_exact() {
    // ceil(50 * (log2(1024) + ln(10))) = ceil(615.129...) = 616
    assert_eq!(rk_sample_size(1024, 0.1, 0.1), 616);
    // ceil(2 * (3 + ln 2)) = ceil(7.386...) = 8
    assert_eq!(rk_sample_size(8, 0.5, 0.5), 8);
    // Smaller epsilon must not shrink the sample.
    assert!(rk_sample_size(1024, 0.05, 0.1) > rk_sample_size(1024, 0.1, 0.1));
}

#[test]
fn path_graph_exact_betweenness() {
    // Path 0-1-2-3-4: node2 lies on 4 pairs, nodes1/3 on 3 each.
    assert_eq!(
        scores(5, json!([[0, 1], [1, 2], [2, 3], [3, 4]])),
        vec![0.0, 3.0, 4.0, 3.0, 0.0]
    );
}

#[test]
fn star_and_cycle_exact() {
    // Star centre carries all C(4,2)=6 leaf pairs.
    assert_eq!(
        scores(5, json!([[0, 1], [0, 2], [0, 3], [0, 4]])),
        vec![6.0, 0.0, 0.0, 0.0, 0.0]
    );
    // C4: each opposite pair splits over two shortest paths -> 0.5 each.
    assert_eq!(
        scores(4, json!([[0, 1], [1, 2], [2, 3], [3, 0]])),
        vec![0.5, 0.5, 0.5, 0.5]
    );
}

#[test]
fn bridge_between_triangles_and_isolated_node() {
    // Two triangles joined by 2-3: bridge endpoints carry 2*3=6 pairs.
    let s = scores(
        7,
        json!([[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [2, 3]]),
    );
    assert_eq!(s, vec![0.0, 0.0, 6.0, 6.0, 0.0, 0.0, 0.0]);
    // Isolated node 6 is never a source: 6 candidates, all taken.
    let out = handle_op(
        "betweenness",
        &json!({"n": 7, "edges": [[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]]}),
    )
    .unwrap();
    assert_eq!(out["n_sources"], 6);
    assert_eq!(out["top_k"][0]["node"], 2);
    assert_eq!(out["top_k"][0]["score"], 6.0);
    assert_eq!(out["top_k"][1]["node"], 3);
}

#[test]
fn duplicate_and_self_edges_do_not_change_scores() {
    let plain = scores(3, json!([[0, 1], [1, 2]]));
    let noisy = scores(3, json!([[0, 1], [1, 0], [0, 1], [1, 1], [1, 2], [2, 1]]));
    assert_eq!(plain, vec![0.0, 1.0, 0.0]);
    assert_eq!(plain, noisy);
}

#[test]
fn rng_deterministic_and_predicates_and_errors() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    for _ in 0..16 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    let mut r = Rng::new(0); // zero seed is replaced, never stuck at 0
    assert_ne!(r.next_u64(), 0);
    let sample = Rng::new(7).sample_distinct(10, 4);
    let mut sorted = sample.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 4);
    assert!(sample.iter().all(|&i| i < 10));
    assert_eq!(predicate_name(0), "defines");
    assert_eq!(predicate_name(5), "contains");
    assert_eq!(predicate_name(99), "?");
    assert!(handle_op("betweenness", &json!({"n": 2, "edges": [[0, 2]]})).is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n": 2, "edges": [[0, 1]], "epsilon": 0.0})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n": 2, "edges": [[0, 1]], "delta": 1.0})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
