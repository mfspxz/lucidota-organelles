use ref_leader_election::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved78() {
    // Absent phases default, empty graph, duplicate adjacency dedup.
    let out = handle_op("mis", &json!({"graph":{},"seed":7})).unwrap();
    assert_eq!(out["leaders"], json!([]));
    let out = handle_op(
        "mis",
        &json!({"graph":{"0":[1,1],"1":[0,0]},"seed":1,"phases":0}),
    )
    .unwrap();
    assert_eq!(out["leaders"], json!([0]));
    assert_eq!(
        handle_op("broadcast", &json!({"phase":4,"step":2})).unwrap()["p"],
        json!(0.25)
    );
}
#[test]
fn manifest_schemas_closed78() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("broadcast", vec!["phase", "step"]),
        ("mis", vec!["graph", "seed", "phases"]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn echo_bounded78() {
    let mut i = json!({"phase": 4, "step": 2});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("broadcast", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first78() {
    // Mistyped/out-of-range phases masked by missing/malformed graph+seed.
    let e = handle_op("mis", &json!({"phases": "x"})).unwrap_err();
    assert!(e.message.contains("phases"), "{}", e.message);
    let e = handle_op("mis", &json!({"graph": "x", "seed": 1, "phases": 9999})).unwrap_err();
    assert!(e.message.contains("phases"), "{}", e.message);
    let e = handle_op("mis", &json!({"phases": -1})).unwrap_err();
    assert!(e.message.contains("phases"), "{}", e.message);
}
#[test]
fn shape_and_work_budget78() {
    // Total adjacency cap masked by a mistyped entry in an earlier node:
    // borrowed shape cap must fire before entry conversion.
    let mut graph = serde_json::Map::new();
    graph.insert("0".to_string(), json!(["x"]));
    graph.insert("1".to_string(), json!((0..100_001).collect::<Vec<i64>>()));
    let e = handle_op("mis", &json!({"graph": graph, "seed": 1, "phases": 0})).unwrap_err();
    assert!(e.message.contains("adjacency exceeds"), "{}", e.message);
    // Work budget counted nodes*phases only; clash/union scans walk
    // adjacency per phase, so edges belong in the budget. Star with
    // 9000 nodes / 17998 adjacency entries at 1024 phases.
    let mut graph = serde_json::Map::new();
    graph.insert("0".to_string(), json!((1..9000).collect::<Vec<i64>>()));
    for i in 1..9000 {
        graph.insert(i.to_string(), json!([0]));
    }
    let e = handle_op("mis", &json!({"graph": graph, "seed": 1, "phases": 1024})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
}
#[test]
fn guard_property78() {
    // Leaders form an independent set; p is monotone in step.
    let path = json!({"0":[1],"1":[0,2],"2":[1,3],"3":[2,4],"4":[3]});
    for seed in [1, 42, 7] {
        let out = handle_op("mis", &json!({"graph": path, "seed": seed})).unwrap();
        let leaders: Vec<i64> = serde_json::from_value(out["leaders"].clone()).unwrap();
        for w in leaders.windows(2) {
            assert!(w[1] - w[0] > 1, "adjacent leaders {leaders:?}");
        }
    }
    let p = |step: i64| {
        handle_op("broadcast", &json!({"phase": 8, "step": step})).unwrap()["p"]
            .as_f64()
            .unwrap()
    };
    assert!(p(1) < p(4) && p(4) < p(8) && p(8) == 1.0);
}
