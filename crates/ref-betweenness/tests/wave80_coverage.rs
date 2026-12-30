use ref_betweenness::{handle_op, manifest, rk_sample_size};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // n=0 empty and absent epsilon/delta/seed defaults pinned.
    let v = handle_op("betweenness", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["scores"], json!([]));
    let v = handle_op("betweenness", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["scores"], json!([0.0, 1.0, 0.0]));
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        for k in [
            "n",
            "edges",
            "node_types",
            "node_ids",
            "type_names",
            "epsilon",
            "delta",
            "seed",
        ] {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo80() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "epsilon":big})
    )
    .is_err());
    let mut i = json!({"n":2,"edges":[[0,1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("betweenness", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_and_identity80() {
    // Mistyped optional epsilon masked by malformed edges.
    let e = handle_op(
        "betweenness",
        &json!({"n":2,"edges":"x",
        "epsilon":"0.1"}),
    )
    .unwrap_err();
    assert!(e.message.contains("epsilon"), "{}", e.message);
    // Mistyped optional node_types masked by malformed edges.
    let e = handle_op(
        "betweenness",
        &json!({"n":2,"edges":"x",
        "node_types":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("node_types"), "{}", e.message);
    // Identities unbounded / control characters accepted.
    let long = "a".repeat(5000);
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_ids":[long,"b"]})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "node_ids":["a\u{1}b","b"]})
    )
    .is_err());
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],
        "type_names":["a\u{1}b"]})
    )
    .is_err());
}
#[test]
fn overflow_fallback80() {
    // 1/delta overflowed for subnormal delta although ln(1/delta) is finite.
    let expect = ((0.5 / 0.01) * (10.0 - (5e-324f64).ln())).ceil() as usize;
    assert_eq!(rk_sample_size(1024, 0.1, 5e-324), expect);
    assert!(rk_sample_size(1024, 0.1, 5e-324) < usize::MAX);
}
#[test]
fn guard_property80() {
    let v = handle_op(
        "betweenness",
        &json!({"n":5,
        "edges":[[0,1],[1,2],[2,3],[3,4]]}),
    )
    .unwrap();
    let s: Vec<f64> = serde_json::from_value(v["scores"].clone()).unwrap();
    assert!(s.iter().all(|x| *x >= 0.0));
    assert_eq!(s[0], 0.0);
    assert!((s[1] - s[3]).abs() < 1e-12 && s[2] >= s[1]);
}
