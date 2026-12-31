// Wave87: 14->20. 1 valid + 3 defect + 2 guard (already hardened wave55).
use ref_union_find::{connected_components, handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "cluster",
        &json!({"n":3,"pairs":[[0,1,0.5]],"threshold":0.5}),
    )
    .unwrap();
    assert_eq!(out["pairs_used"], json!(1)); // >= threshold pinned
    let out = handle_op("components", &json!({"n":3,"edges":[[0,1]]})).unwrap();
    assert_eq!(out["sizes"], json!([2, 1]));
}
#[test]
fn defect_manifest_schema_closed_and_typed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{s}");
        assert_eq!(s["properties"]["n"]["type"], json!("integer"), "{s}");
        assert_eq!(s["properties"]["n"]["maximum"], json!(1000000), "{s}");
    }
    let cl = &m["contracts"][0]["input_schema"];
    assert_eq!(cl["properties"]["pairs"]["maxItems"], json!(100000));
    assert_eq!(cl["properties"]["threshold"]["type"], json!("number"));
    assert_eq!(
        m["contracts"][1]["input_schema"]["properties"]["edges"]["maxItems"],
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
    let e = handle_op("components", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
}
#[test]
fn defect_exact_integer_score_threshold() {
    // 2^53+1 rounds to 2^53 as f64: score below threshold 2^53+2 must not count,
    // and score 2^53+1 at threshold 2^53+1 must count (exact i128 compare).
    let big = 9007199254740993u64; // 2^53+1
    let out = handle_op(
        "cluster",
        &json!({"n":2,"pairs":[[0,1,big]],"threshold":big+1}),
    )
    .unwrap();
    assert_eq!(out["pairs_used"], json!(0), "{out}");
    let out = handle_op(
        "cluster",
        &json!({"n":2,"pairs":[[0,1,big]],"threshold":big}),
    )
    .unwrap();
    assert_eq!(out["pairs_used"], json!(1), "{out}");
    // negative i64 branch: -2^53-1 < threshold -2^53
    let neg = -9007199254740993i64;
    let out = handle_op(
        "cluster",
        &json!({"n":2,"pairs":[[0,1,neg]],"threshold":neg+1}),
    )
    .unwrap();
    assert_eq!(out["pairs_used"], json!(0), "{out}");
}
#[test]
fn guard_components_brute_force_small() {
    // All graphs on 4 nodes vs BFS partition sizes.
    let pairs = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    for mask in 0..64u32 {
        let edges: Vec<_> = pairs
            .iter()
            .enumerate()
            .filter(|(i, _)| mask >> i & 1 == 1)
            .map(|(_, &e)| e)
            .collect();
        let r = connected_components(4, &edges);
        assert_eq!(r.sizes.iter().sum::<usize>(), 4);
        for &(a, b) in &edges {
            assert_eq!(r.comp[a], r.comp[b]);
        }
        // distinct components => no edge between (checked) and sizes sorted desc
        assert!(r.sizes.windows(2).all(|w| w[0] >= w[1]));
        assert_eq!(r.n_singletons, r.sizes.iter().filter(|&&s| s == 1).count());
    }
}
#[test]
fn guard_cap_boundary_and_order_invariance() {
    assert!(handle_op("components", &json!({"n":1000001,"edges":[]})).is_err());
    let a = handle_op(
        "cluster",
        &json!({"n":4,"pairs":[[0,1,2.0],[2,3,2.0]],"threshold":1}),
    )
    .unwrap();
    let b = handle_op(
        "cluster",
        &json!({"n":4,"pairs":[[3,2,2.0],[1,0,2.0]],"threshold":1}),
    )
    .unwrap();
    assert_eq!(a, b);
}
