// Wave5 thin-coverage: ref-linkpred had 1 manifest test / 658 src LOC.
use ref_linkpred::handle_op;
use serde_json::json;
#[test]
fn scores_two_common_neighbours() {
    let inp = json!({"n":4,"edges":[[0,2],[1,2],[0,3],[1,3]],"pairs":[[0,1]]});
    let r = handle_op("scores", &inp).unwrap();
    let s = &r["scores"][0];
    assert_eq!(s["cn"], 2.0);
    assert_eq!(s["common_neighbours"], 2);
    assert_eq!(s["adjacent"], false);
    assert!((s["resource_allocation"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((s["adamic_adar"].as_f64().unwrap() - 2.0 / (2.0f64).ln()).abs() < 1e-12);
}
#[test]
fn scores_adjacent_and_none() {
    let inp = json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,1],[0,2]]});
    let r = handle_op("scores", &inp).unwrap();
    assert_eq!(r["scores"][0]["adjacent"], true);
    assert_eq!(r["scores"][0]["cn"], 0.0);
    assert_eq!(r["scores"][1]["adjacent"], false);
    assert_eq!(r["scores"][1]["cn"], 1.0);
}
#[test]
fn candidates_path_endpoints() {
    let r = handle_op("candidates", &json!({"n":3,"edges":[[0,1],[1,2]],"seed":7})).unwrap();
    assert_eq!(r["n_candidates"], 1);
    assert_eq!(r["sample"], json!([[0, 2]]));
    assert_eq!(r["truncated"], false);
}
#[test]
fn evaluate_ring_deterministic_finite() {
    let edges: Vec<_> = (0..12).map(|i| json!([i, (i + 1) % 12])).collect();
    let inp = json!({"n":12,"edges":edges,"seed":42});
    let a = handle_op("evaluate", &inp).unwrap();
    let b = handle_op("evaluate", &inp).unwrap();
    assert_eq!(a, b);
    assert!(a["n_pairs_total"].as_u64().unwrap() > 0);
}
#[test]
fn bad_pair_and_unknown_op_err() {
    assert!(handle_op("scores", &json!({"n":2,"edges":[[0,1]],"pairs":[[0,5]]})).is_err());
    assert!(handle_op("nope", &json!({"n":2,"edges":[[0,1]]})).is_err());
}
