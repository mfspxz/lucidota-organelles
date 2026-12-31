// Wave87: 14->20. 1 valid + 4 defect + 1 guard (empty-graph delta already finite, labelled).
use ref_pagerank::{handle_op, manifest, pagerank_teleport};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op("pagerank", &json!({"n":3,"edges":[[0,1],[1,2],[2,0]]})).unwrap();
    let s: f64 = out["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((s - 1.0).abs() < 1e-6, "{s}");
    assert!(handle_op("ppr", &json!({"n":2,"edges":[[0,1]],"seeds":[0,0]})).is_ok());
}
#[test]
fn defect_manifest_schema_closed_and_typed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{s}");
        assert_eq!(s["properties"]["n"]["maximum"], json!(1000000), "{s}");
        assert_eq!(s["properties"]["edges"]["maxItems"], json!(100000), "{s}");
    }
    assert_eq!(
        m["contracts"][1]["input_schema"]["properties"]["seeds"]["maxItems"],
        json!(100000)
    );
}
#[test]
fn defect_unknown_field_and_op_echo_bounded() {
    let huge = "x".repeat(100_000);
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([]));
    obj.insert(huge.clone(), json!(1));
    let e = handle_op("pagerank", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
}
#[test]
fn defect_mistyped_seeds_not_masked_by_bad_edges() {
    // Seeds validated before edge rows: error must name seeds, not edges.
    let e = handle_op("ppr", &json!({"n":2,"edges":[[0,99]],"seeds":["x"]})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op("ppr", &json!({"n":2,"edges":"bad","seeds":[1.5]})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
}
#[test]
fn defect_teleport_overflow_rescaled() {
    // [1e308,5e307] sum overflows to inf -> uniform fallback loses 2:1 ratio.
    let r = pagerank_teleport(2, &[], &[1.5e308, 7.5e307], 0.0);
    assert!((r.scores[0] - 2.0 / 3.0).abs() < 1e-9, "{:?}", r.scores);
    assert!((r.scores[1] - 1.0 / 3.0).abs() < 1e-9, "{:?}", r.scores);
}
#[test]
fn guard_cycle_symmetry_and_mass() {
    // Directed cycle: all scores equal by symmetry, mass conserved.
    for n in [1usize, 2, 3, 7, 16] {
        let edges: Vec<_> = (0..n).map(|i| (i, (i + 1) % n)).collect();
        let r = ref_pagerank::pagerank(n, &edges);
        assert!(
            (r.scores.iter().sum::<f64>() - 1.0).abs() < 1e-9,
            "n={n} {:?}",
            r.scores
        );
        assert!(
            r.scores.iter().all(|s| (s - 1.0 / n as f64).abs() < 1e-6),
            "n={n} {:?}",
            r.scores
        );
    }
    let r = pagerank_teleport(0, &[], &[], 0.85);
    assert!(r.scores.is_empty() && r.l1_delta == 0.0);
}
