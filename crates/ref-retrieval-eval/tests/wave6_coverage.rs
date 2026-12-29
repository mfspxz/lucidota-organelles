// Wave6 thin-coverage: ref-retrieval-eval had 1 manifest test / 402 src LOC.
use ref_retrieval_eval::{distinct_in_top, handle_op, rank_of_answer, HitSummary};
use serde_json::json;
use std::collections::HashSet;

fn set(xs: &[&str]) -> HashSet<String> {
    xs.iter().map(|s| s.to_string()).collect()
}
fn list(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

#[test]
fn rank_of_answer_first_hit_1_based() {
    let ranking = list(&["a", "b", "c"]);
    assert_eq!(rank_of_answer(&ranking, &set(&["c"])), Some(3));
    assert_eq!(rank_of_answer(&ranking, &set(&["b", "c"])), Some(2));
    assert_eq!(rank_of_answer(&ranking, &set(&["x"])), None);
    assert_eq!(rank_of_answer(&[], &set(&["a"])), None);
}

#[test]
fn distinct_in_top_counts_groups_not_ids() {
    let ranking = list(&["a", "b", "c", "d"]);
    let group = |id: &str| match id {
        "a" | "b" => "g1".to_string(),
        _ => "g2".to_string(),
    };
    assert_eq!(distinct_in_top(&ranking, 2, group), 1);
    assert_eq!(distinct_in_top(&ranking, 10, group), 2);
    assert_eq!(distinct_in_top(&ranking, 0, group), 0);
}

#[test]
fn hit_summary_exact_aggregates() {
    let s = HitSummary::from_ranks(&[Some(1), Some(5), None, Some(11)]);
    assert_eq!(s.n, 4);
    assert_eq!(s.hit_at_1, 1);
    assert_eq!(s.hit_at_5, 2);
    assert_eq!(s.hit_at_10, 2);
    assert_eq!(s.hit_at_50, 3);
    assert!((s.mrr - 0.3227272727272727).abs() < 1e-12);
    assert!((s.mean_hit_rank.unwrap() - 17.0 / 3.0).abs() < 1e-12);
    assert!((s.rate_at_10() - 0.5).abs() < 1e-12);

    let empty = HitSummary::from_ranks(&[]);
    assert_eq!(empty.mrr, 0.0);
    assert_eq!(empty.mean_hit_rank, None);
    assert_eq!(empty.rate_at_10(), 0.0);
}

#[test]
fn self_retrieval_tie_group_and_id_rank() {
    let inp = json!({"ids": ["a", "b", "c"],
                     "vectors": [[1.0, 0.0], [2.0, 0.0], [0.0, 1.0]],
                     "query_id": "a", "keep": 3});
    let r = handle_op("self_retrieval", &inp).unwrap();
    assert_eq!(r["tie_size"], 2);
    assert_eq!(r["self_rank_id_asc"], 1);
    assert_eq!(r["top"][0]["id"], "a");
    assert_eq!(r["top"][1]["id"], "b");
    assert_eq!(r["top"][2]["id"], "c");
    assert!((r["top"][2]["cosine"].as_f64().unwrap()).abs() < 1e-6);

    let mut inp_b = inp.clone();
    inp_b["query_id"] = json!("b");
    let r = handle_op("self_retrieval", &inp_b).unwrap();
    assert_eq!(r["self_rank_id_asc"], 2);
}

#[test]
fn self_retrieval_rejects_zero_and_ragged() {
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids": ["a"], "vectors": [[0.0, 0.0]], "query_index": 0})
    )
    .is_err());
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids": ["a", "b"], "vectors": [[1.0], [1.0, 0.0]], "query_index": 0})
    )
    .is_err());
}

#[test]
fn eval_known_item_ranks_and_summary() {
    let inp = json!({
        "name": "t", "seed": "s",
        "groups": {"ans": "g", "y": "g"},
        "queries": [{
            "chunk_id": "ans", "answer_ids": ["ans"],
            "fts_phrase": ["x", "ans"], "fts_term": ["ans"],
            "vector_raw": ["ans", "y"]
        }]
    });
    let r = handle_op("eval", &inp).unwrap();
    assert_eq!(r["n_queries"], 1);
    let q = &r["per_query"][0];
    assert_eq!(q["rank_fts_phrase"], 2);
    assert_eq!(q["rank_fts_term"], 1);
    assert_eq!(q["rank_vector_raw"], 1);
    assert_eq!(q["rank_rrf_dedup"], 1);
    assert_eq!(q["oracle_in_pool"], true);
    // ans and y share a group: 1 distinct text in top-10.
    assert_eq!(q["vector_top10_distinct_texts"], 1);
    assert_eq!(r["summary"]["oracle_hit_at_10"], 1.0);
    assert_eq!(r["summary"]["reranker_gap_points"], 0.0);
    assert_eq!(r["summary"]["fts_phrase"]["hit_at_1"], 0);
    assert_eq!(r["summary"]["fts_phrase"]["hit_at_5"], 1);

    assert!(handle_op("eval", &json!({"queries": [{"chunk_id": "a"}]})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
