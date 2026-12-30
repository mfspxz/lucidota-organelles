//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_3hop::handle_op;
use serde_json::json;

// 0 file, 1 dep, 2 file, 3 dep, 4 dep; edges 0-1, 1-2, 2-3, 0-4.
// Candidates: (0,3) via 1,2 and (2,4) via 1,0; raw=1, deg_a=deg_b=2,
// l3_norm=1/2, l3_ra=1, katz3=1e-6.
fn graph() -> serde_json::Value {
    json!({
        "n": 5,
        "node_types": ["file", "dependency", "file", "dependency", "dependency"],
        "edges": [[0, 1], [1, 2], [2, 3], [0, 4]]
    })
}

#[test]
fn exact_candidates_evaluate() {
    let o = handle_op("candidates", &graph()).unwrap();
    assert_eq!(o["n_candidates"], 2);
    assert_eq!(o["n_files"], 2);
    let top = &o["top_l3_norm"][0];
    assert_eq!(top["file"], 0);
    assert_eq!(top["dep"], 3);
    assert!((top["l3_norm"].as_f64().unwrap() - 0.5).abs() < 1e-15);
    assert!((top["l3_ra"].as_f64().unwrap() - 1.0).abs() < 1e-15);
    assert!((top["katz3"].as_f64().unwrap() - 1e-6).abs() < 1e-18);
    assert_eq!(top["raw_l3"], 1);
    let mut v = graph();
    v["positives"] = json!([[0, 3]]);
    let e = handle_op("evaluate", &v).unwrap();
    assert_eq!(e["n_positives"], 1);
    let m = &e["models"][0];
    assert_eq!(m["model"], "l3-norm");
    assert!((m["auc"].as_f64().unwrap() - 0.5).abs() < 1e-15); // tied scores
    assert!((m["precision_at_100"].as_f64().unwrap() - 0.5).abs() < 1e-15);
    assert!((m["recall_at_10000"].as_f64().unwrap() - 1.0).abs() < 1e-15);
}

#[test]
fn files_validation_dedup() {
    let single = handle_op("candidates", &graph()).unwrap();
    let mut v = graph();
    v["files"] = json!([0, 0, 2, 2]);
    // Duplicate files must not double-count raw paths.
    assert_eq!(handle_op("candidates", &v).unwrap(), single);
    for bad in [
        json!(["x"]),
        json!([99]),
        json!([-1]),
        json!("x"),
        json!([0.5]),
    ] {
        let mut v = graph();
        v["files"] = bad.clone();
        assert!(handle_op("candidates", &v).is_err(), "{bad}");
    }
}

#[test]
fn pred_validation() {
    for bad_edge in [
        json!([0, 1, 256]),
        json!([0, 1, "x"]),
        json!([0, 1, 6]),
        json!([0, 1, -1]),
    ] {
        let mut v = graph();
        v["edges"] = json!([bad_edge, [1, 2], [2, 3], [0, 4]]);
        assert!(handle_op("candidates", &v).is_err(), "{v}");
    }
    // Absent pred (default 4) and explicit in-range pred both work.
    let mut v = graph();
    v["edges"] = json!([[0, 1, 0], [1, 2, 5], [2, 3], [0, 4]]);
    assert!(handle_op("candidates", &v).is_ok());
}

#[test]
fn positives_and_auc_undefined() {
    for bad in [
        json!([[0, 99]]),
        json!([[0, 4294967296u64]]),
        json!([[0, -1]]),
    ] {
        let mut v = graph();
        v["positives"] = bad.clone();
        assert!(handle_op("evaluate", &v).is_err(), "{bad}");
    }
    // AUC undefined with no positives or no negatives: reject, not null.
    let mut v = graph();
    v["positives"] = json!([]);
    assert!(handle_op("evaluate", &v).is_err());
    let mut v = graph();
    v["positives"] = json!([[0, 3], [2, 4]]);
    assert!(handle_op("evaluate", &v).is_err());
}

#[test]
fn topk_maxdepth_mistyped_bounds() {
    for bad in [json!("x"), json!(0), json!(10001), json!(-1)] {
        let mut v = graph();
        v["top_k"] = bad.clone();
        assert!(handle_op("candidates", &v).is_err(), "{bad}");
    }
    for bad in [json!("x"), json!(-1), json!(1.5)] {
        let mut v = graph();
        v["src"] = json!(0);
        v["max_depth"] = bad.clone();
        assert!(handle_op("distances", &v).is_err(), "{bad}");
    }
    let mut v = graph();
    v["src"] = json!(0);
    let o = handle_op("distances", &v).unwrap();
    assert_eq!(o["max_depth"], 3);
    assert_eq!(o["distances"], json!([0, 1, 2, 3, 1]));
}

#[test]
fn edges_node_type_bounds_unknown_op_first() {
    let mut v = graph();
    v["edges"] = json!(vec![json!([0, 1]); 1_000_001]);
    assert!(handle_op("candidates", &v).is_err());
    let mut v = graph();
    v["node_types"] = json!([
        "x".repeat(65),
        "dependency",
        "file",
        "dependency",
        "dependency"
    ]);
    assert!(handle_op("candidates", &v).is_err());
    // Unknown op is not_found even when the payload is garbage.
    let e = handle_op("nope", &json!({"n": "garbage"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
