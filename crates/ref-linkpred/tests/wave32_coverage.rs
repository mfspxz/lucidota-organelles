// Wave32: ref-linkpred was 6-test (813 LOC).
use ref_linkpred::handle_op;
use serde_json::json;
#[test]
fn scores_path_exact() {
    let inp = json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2]]});
    let r = handle_op("scores", &inp).unwrap();
    let s = &r["scores"][0];
    assert_eq!(s["cn"], 1.0);
    assert!((s["adamic_adar"].as_f64().unwrap() - 1.0 / (2.0f64).ln()).abs() < 1e-12);
    assert_eq!(s["resource_allocation"], 0.5);
    assert_eq!(s["adjacent"], false);
}
#[test]
fn graph_shim_not_silently_truncated_or_defaulted() {
    for bad in [
        json!({"n":2,"edges":[[0,1,256]],"pairs":[[0,1]]}),
        json!({"n":2,"edges":[[0,1,"x"]],"pairs":[[0,1]]}),
        json!({"n":2,"edges":[[0,1]],"pairs":[[0,1]],"node_types":[0,999]}),
        json!({"n":2,"edges":[[0,1]],"pairs":[[0,1]],"node_ids":["a"]}),
        json!({"n":2,"edges":[[0,1]],"pairs":[[0,1]],"node_ids":["a",7]}),
        json!({"n":2,"edges":[[0,1]],"pairs":[[0,1]],"type_names":"x"}),
    ] {
        assert!(handle_op("scores", &bad).is_err(), "{bad}");
    }
}
#[test]
fn optionals_mistyped_rejected_defaults_kept() {
    for (op, bad) in [
        (
            "candidates",
            json!({"n":3,"edges":[[0,1],[1,2]],"seed":"7"}),
        ),
        (
            "candidates",
            json!({"n":3,"edges":[[0,1],[1,2]],"sample_cap":"5"}),
        ),
        (
            "candidates",
            json!({"n":3,"edges":[[0,1],[1,2]],"sample_cap":10001}),
        ),
        ("predict", json!({"n":3,"edges":[[0,1],[1,2]],"date":7})),
        ("predict", json!({"n":3,"edges":[[0,1],[1,2]],"run_id":7})),
        ("evaluate", json!({"n":3,"edges":[[0,1],[1,2]],"seed":-1})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
    let long = "x".repeat(65);
    assert!(handle_op("predict", &json!({"n":3,"edges":[[0,1],[1,2]],"date":long})).is_err());
    // absent optionals keep defaults
    let r = handle_op("candidates", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(r["sample"], json!([[0, 2]]));
    let p = handle_op("predict", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(p["predictions"][0]["date"], "unspecified");
}
#[test]
fn evaluate_undefined_auc_rejected_not_null() {
    // no edges: no held-out positives, AUC was NaN -> JSON null
    assert!(handle_op("evaluate", &json!({"n":3,"edges":[],"seed":1})).is_err());
    // single edge: holdout rounds to 0 positives
    assert!(handle_op("evaluate", &json!({"n":2,"edges":[[0,1]],"seed":1})).is_err());
    // ring: held-out positive exists but never reaches candidates;
    // historical result preserved, null AUC labelled auc_defined=false
    let edges: Vec<_> = (0..12).map(|i| json!([i, (i + 1) % 12])).collect();
    let r = handle_op("evaluate", &json!({"n":12,"edges":edges,"seed":42})).unwrap();
    assert_eq!(r["auc_defined"], false);
    assert!(r["models"][0]["auc"].is_null());
}
#[test]
fn pairs_bounded_and_self_pair_rejected() {
    assert!(handle_op("scores", &json!({"n":2,"edges":[[0,1]],"pairs":[[0,0]]})).is_err());
    let big = json!({"n":2,"edges":[[0,1]],"pairs":vec![json!([0,1]); 10_001]});
    assert!(handle_op("scores", &big).is_err());
    let big_edges = json!({"n":2,"edges":vec![json!([0,1]); 1_000_001],"pairs":[[0,1]]});
    assert!(handle_op("scores", &big_edges).is_err());
}
#[test]
fn unknown_op_before_graph_parse_and_non_object() {
    assert_eq!(
        handle_op("nope", &json!({"n":"garbage"})).unwrap_err().code,
        "not_found"
    );
    assert!(handle_op("scores", &json!([1])).is_err());
}
