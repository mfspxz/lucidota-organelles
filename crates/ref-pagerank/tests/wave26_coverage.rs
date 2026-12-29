use ref_pagerank::{handle_op, pagerank, pagerank_teleport, ppr, top_k};
use serde_json::json;
#[test]
fn exact_small_graphs() {
    let r = pagerank(2, &[(0, 1)]);
    assert!(
        (r.scores[0] - 0.350877193978092).abs() < 1e-6,
        "{:?}",
        r.scores
    );
    assert!((r.scores[1] - 0.649122806021908).abs() < 1e-6);
    assert!((r.scores.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    let m = pagerank(2, &[(0, 1), (1, 0)]);
    assert!((m.scores[0] - 0.5).abs() < 1e-9 && (m.scores[1] - 0.5).abs() < 1e-9);
    assert_eq!(pagerank(1, &[]).scores, vec![1.0]);
    // duplicate edges deduped: same as single edge
    assert_eq!(pagerank(2, &[(0, 1), (0, 1)]).scores, r.scores);
    let out = handle_op("pagerank", &json!({"n": 2, "edges": [[0, 1]]})).unwrap();
    assert_eq!(out["top_k"][0]["node"], json!(1));
}
#[test]
fn duplicate_seeds_still_sum_to_one() {
    let e = vec![(0, 1), (1, 2), (2, 0), (3, 0)];
    let single = ppr(4, &e, &[3]);
    let dup = ppr(4, &e, &[3, 3]);
    assert_eq!(dup.scores, single.scores);
    assert!((dup.scores.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    let out = handle_op(
        "ppr",
        &json!({"n": 4, "edges": [[0,1],[1,2],[2,0],[3,0]], "seeds": [3, 3]}),
    )
    .unwrap();
    let sum: f64 = out["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((sum - 1.0).abs() < 1e-9, "sum={sum}");
}
#[test]
fn mistyped_seeds_and_unknown_op() {
    for seeds in [
        json!(["a", 1]),
        json!([1.5]),
        json!([null]),
        json!([true]),
        json!([-1]),
    ] {
        assert!(
            handle_op("ppr", &json!({"n": 2, "edges": [[0, 1]], "seeds": seeds})).is_err(),
            "seeds={seeds}"
        );
    }
    // unknown op reported as not_found before graph parsing
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn unbounded_edges_and_seeds_rejected() {
    let edges: Vec<Vec<u64>> = (0..100_001).map(|_| vec![0, 1]).collect();
    assert!(handle_op("pagerank", &json!({"n": 2, "edges": edges})).is_err());
    let seeds: Vec<u64> = (0..100_001).map(|_| 0).collect();
    assert!(handle_op("ppr", &json!({"n": 2, "edges": [[0, 1]], "seeds": seeds})).is_err());
}
#[test]
fn direct_out_of_range_no_panic() {
    let base = pagerank(2, &[(0, 1)]);
    assert_eq!(pagerank(2, &[(0, 5), (9, 1), (0, 1)]).scores, base.scores);
    // no valid seeds: uniform teleport fallback, still sums to 1
    for seeds in [&[][..], &[7][..]] {
        let r = ppr(2, &[(0, 1)], seeds);
        assert!(r.scores.iter().all(|s| s.is_finite()));
        assert!(
            (r.scores.iter().sum::<f64>() - 1.0).abs() < 1e-9,
            "{seeds:?} {:?}",
            r.scores
        );
    }
    assert_eq!(pagerank(0, &[]).scores, Vec::<f64>::new());
}
#[test]
fn direct_teleport_damping_sanitized() {
    for (tel, damp) in [
        (vec![1.0], 0.85),
        (vec![f64::NAN, f64::INFINITY], 0.85),
        (vec![0.5, 0.5], f64::NAN),
        (vec![0.5, 0.5], 2.0),
        (vec![0.5, 0.5], -1.0),
        (vec![0.0, 0.0], 0.85),
        (vec![2.0, 2.0], 0.85),
    ] {
        let r = pagerank_teleport(2, &[(0, 1)], &tel, damp);
        assert!(
            r.scores.iter().all(|s| s.is_finite()),
            "tel={tel:?} damp={damp} {:?}",
            r.scores
        );
        assert!(
            (r.scores.iter().sum::<f64>() - 1.0).abs() < 1e-6,
            "tel={tel:?} damp={damp} {:?}",
            r.scores
        );
    }
    // top_k beyond length and tie order by node id
    assert_eq!(top_k(&[0.5, 0.5], 10), vec![(0, 0.5), (1, 0.5)]);
    assert_eq!(top_k(&[], 3), Vec::<(usize, f64)>::new());
}
