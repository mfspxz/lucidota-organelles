//! Wave63 coverage: unknown/cross-op fields, integral floats, candidate
//! work budget, list caps before conversion, direct-API guards (HOLD Jan1).
use ref_3hop::{auc_mann_whitney, bfs_distances, handle_op, manifest};
use serde_json::json;

fn graph() -> serde_json::Value {
    json!({
        "n": 5,
        "node_types": ["file", "dependency", "file", "dependency", "dependency"],
        "edges": [[0, 1], [1, 2], [2, 3], [0, 4]]
    })
}

#[test]
fn valid_semantics_preserved() {
    let o = handle_op("candidates", &graph()).unwrap();
    assert_eq!(o["n_candidates"], 2);
    assert_eq!(o["top_l3_norm"][0]["file"], 0);
    assert_eq!(o["top_l3_norm"][0]["dep"], 3);
    // Non-file/dependency node kinds are legitimate passthrough nodes.
    let mut v = graph();
    v["node_types"][4] = json!("module");
    assert!(handle_op("candidates", &v).is_ok());
    let mut v = graph();
    v["src"] = json!(0);
    let d = handle_op("distances", &v).unwrap();
    assert_eq!(d["distances"], json!([0, 1, 2, 3, 1]));
    assert_eq!(d["max_depth"], 3);
}

#[test]
fn unknown_and_cross_op_fields_rejected() {
    // Typo'd "topk" silently fell back to the default; cross-op fields
    // (positives on candidates, top_k on distances, src on evaluate)
    // were ignored; schemas were open.
    let mut v = graph();
    v["topk"] = json!(1);
    assert!(handle_op("candidates", &v).is_err());
    let mut v = graph();
    v["positives"] = json!([[0, 3]]);
    assert!(handle_op("candidates", &v).is_err());
    let mut v = graph();
    v["src"] = json!(0);
    v["top_k"] = json!(2);
    assert!(handle_op("distances", &v).is_err());
    let mut v = graph();
    v["positives"] = json!([[0, 3]]);
    v["src"] = json!(0);
    assert!(handle_op("evaluate", &v).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["required"].is_array(), "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}

#[test]
fn integral_floats_accepted_non_integral_rejected() {
    // JSON producers emitting 5.0 / 1.0 were refused by as_u64.
    let v = json!({
        "n": 5.0,
        "node_types": ["file", "dependency", "file", "dependency", "dependency"],
        "edges": [[0.0, 1.0, 4.0], [1, 2], [2, 3], [0, 4]],
        "files": [0.0, 2.0],
        "top_k": 1.0
    });
    let o = handle_op("candidates", &v).unwrap();
    assert_eq!(o["n_candidates"], 2);
    assert_eq!(o["top_l3_norm"].as_array().unwrap().len(), 1);
    let mut v = graph();
    v["src"] = json!(0.0);
    v["max_depth"] = json!(2.0);
    assert_eq!(handle_op("distances", &v).unwrap()["max_depth"], 2);
    let mut v = graph();
    v["positives"] = json!([[0.0, 3.0]]);
    assert!(handle_op("evaluate", &v).is_ok());
    for bad in [json!(5.5), json!(-1.0)] {
        let mut v = graph();
        v["n"] = bad.clone();
        assert!(handle_op("candidates", &v).is_err(), "{bad}");
    }
}

#[test]
fn candidate_work_budget_rejected_not_unbounded() {
    // Layered complete bipartite A(file)-B(dep)-C(file)-D(dep), 70 per
    // layer: 70^4 = 24M innermost path iterations from only 14,700
    // edges; larger layers hang. Over-budget must reject, not grind.
    let layer = 70usize;
    let n = layer * 4;
    let mut types = Vec::new();
    for i in 0..n {
        types.push(if (i / layer).is_multiple_of(2) {
            "file"
        } else {
            "dependency"
        });
    }
    let mut edges = Vec::new();
    for l in 0..3 {
        for a in 0..layer {
            for b in 0..layer {
                edges.push(json!([l * layer + a, (l + 1) * layer + b]));
            }
        }
    }
    let v = json!({"n": n, "node_types": types, "edges": edges,
                   "files": (0..layer).collect::<Vec<_>>()});
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
    // A bad top_k is reported before the expensive compute, not masked by it.
    let mut v2 = v.clone();
    v2["top_k"] = json!("x");
    let e = handle_op("candidates", &v2).unwrap_err();
    assert!(e.message.contains("top_k"), "{}", e.message);
}

#[test]
fn list_caps_before_conversion() {
    // files/positives arrays were unbounded: a million duplicates of a
    // valid id were iterated (and deduplicated) instead of capped.
    let mut v = graph();
    v["files"] = json!(vec![0; 1_000_001]);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(e.message.contains("at most"), "{}", e.message);
    let mut v = graph();
    v["positives"] = json!(vec![json!([0, 3]); 1_000_001]);
    let e = handle_op("evaluate", &v).unwrap_err();
    assert!(e.message.contains("at most"), "{}", e.message);
    // node_types was cloned in full before its length was checked.
    let mut v = graph();
    v["node_types"] = json!(vec!["file"; 1_000_001]);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(e.message.contains("at most"), "{}", e.message);
}

#[test]
fn direct_api_guards_no_panic_no_fake_auc() {
    // Out-of-range neighbour in a hand-built adjacency panicked.
    let adj = vec![vec![7u32], vec![]];
    assert_eq!(bfs_distances(&adj, 0, 3), vec![0, -1]);
    // NaN/inf scores produced a fake finite AUC (ref-auc fixed this in
    // wave32; this copy had not).
    assert!(auc_mann_whitney(&[f64::NAN], &[0.0]).is_nan());
    assert!(auc_mann_whitney(&[1.0], &[f64::INFINITY]).is_nan());
    assert_eq!(auc_mann_whitney(&[2.0], &[1.0]), 1.0);
}
