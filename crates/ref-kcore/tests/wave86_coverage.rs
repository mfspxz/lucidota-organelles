// Wave86: ref-kcore 14 -> 20. Composition: 1 valid + 3 defect + 2 guard
// (already hardened in wave55; guards labelled, no defect invented).
use ref_kcore::{handle_op, k_core, manifest};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let v = handle_op(
        "k_core",
        &json!({"n": 4, "edges": [[0,1],[1,2],[2,3],[3,0],[0,2]]}),
    )
    .unwrap();
    assert_eq!(v["core"], json!([2, 2, 2, 2]));
    assert_eq!(v["max_core"], json!(2));
    // Direct API dedup/self-loop/out-of-range filtering preserved.
    assert_eq!(
        k_core(2, &[(0, 1), (1, 0), (0, 0), (0, 9)]).core,
        vec![1, 1]
    );
}

#[test]
fn defect_manifest_schema_closed_and_typed() {
    let m = serde_json::to_value(manifest()).unwrap();
    let s = &m["contracts"][0]["input_schema"];
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert_eq!(s["required"], json!(["n", "edges"]));
    assert_eq!(s["properties"]["n"]["type"], json!("integer"));
    assert_eq!(s["properties"]["edges"]["type"], json!("array"));
    assert_eq!(s["properties"]["edges"]["maxItems"], json!(1_000_000));
}

#[test]
fn defect_unknown_field_error_echo_bounded() {
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([[0, 1]]));
    obj.insert("x".repeat(100_000), json!(1));
    let e = handle_op("k_core", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {} chars", e.message.len());
}

#[test]
fn defect_unknown_op_error_echo_bounded() {
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(e.message.len() < 300, "echoed {} chars", e.message.len());
}

#[test]
fn guard_brute_force_all_graphs_n5() {
    // Core numbers vs the peeling definition, every graph on 5 nodes.
    let pairs: Vec<(usize, usize)> = (0..5)
        .flat_map(|a| ((a + 1)..5).map(move |b| (a, b)))
        .collect();
    for mask in 0..(1u32 << pairs.len()) {
        let edges: Vec<(usize, usize)> = pairs
            .iter()
            .enumerate()
            .filter(|(i, _)| mask >> i & 1 == 1)
            .map(|(_, &e)| e)
            .collect();
        // Brute: core(v) = max k such that v survives peeling degree < k.
        let mut want = vec![0u32; 5];
        for k in 1..=4u32 {
            let mut alive = [true; 5];
            loop {
                let mut changed = false;
                for v in 0..5 {
                    if !alive[v] {
                        continue;
                    }
                    let deg = edges
                        .iter()
                        .filter(|&&(a, b)| (a == v && alive[b]) || (b == v && alive[a]))
                        .count();
                    if (deg as u32) < k {
                        alive[v] = false;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            for v in 0..5 {
                if alive[v] {
                    want[v] = k;
                }
            }
        }
        assert_eq!(k_core(5, &edges).core, want, "edges {edges:?}");
    }
}

#[test]
fn guard_hist_sums_to_n() {
    for (n, edges) in [
        (0usize, vec![]),
        (1, vec![]),
        (6, vec![(0, 1), (1, 2), (2, 0), (3, 4)]),
    ] {
        let r = k_core(n, &edges);
        assert_eq!(r.hist.iter().map(|(_, c)| c).sum::<usize>(), n);
        assert_eq!(r.max_core, r.core.iter().copied().max().unwrap_or(0));
        assert!(r.hist.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
