use ref_dendritic::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op("gates", &json!({"V":-65.0})).unwrap();
    assert!(v["alpha_m"].as_f64().unwrap() > 0.0);
    let v = handle_op("currents", &json!({"V":-65.0,"m":0.05,"h":0.6,"n":0.32})).unwrap();
    assert!(v["I_L"].as_f64().unwrap().is_finite());
    let v = handle_op("simulate", &json!({"node_order":["a"],"T":0.0})).unwrap();
    assert_eq!(v["V_traces"]["a"], json!([-65.0]));
    let v = handle_op("build_linear", &json!({"n_compartments":2})).unwrap();
    assert_eq!(v["adj"]["0"], json!([[1, 0.1]]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    // simulate adj/V0/I_syn have absent defaults; schema required must match.
    let sim = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "simulate")
        .unwrap();
    assert_eq!(sim["input_schema"]["required"], json!(["node_order"]));
    for k in ["node_order", "adj", "V0", "I_syn", "dt", "T"] {
        assert!(sim["input_schema"]["properties"].get(k).is_some(), "{k}");
    }
    let mut i = json!({"V":-65.0});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("gates", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_and_work_budgets82() {
    let e = handle_op(
        "currents",
        &json!({"V":-65.0,"m":2.0,"h":0.6,"n":0.32,"g_K":-1.0}),
    )
    .unwrap_err();
    assert!(e.message.contains("g_K"), "{}", e.message);
    let e = handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":2.0,"h":0.0,"n":0.0},
        "adj_V":[[0.0,1.0]],"I_syn":0.0,"dt":-1.0}),
    )
    .unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    let e = handle_op("simulate", &json!({"node_order":[42],"dt":-1.0})).unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    // Node identities unbounded/control/total.
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a".repeat(5000)],"T":0.0})
    )
    .is_err());
    assert!(handle_op("simulate", &json!({"node_order":["a\u{1}b"],"T":0.0})).is_err());
    let nodes: Vec<String> = (0..300)
        .map(|i| format!("n{i:03}{}", "x".repeat(3996)))
        .collect();
    assert!(handle_op("simulate", &json!({"node_order":nodes,"T":0.0})).is_err());
    // I_syn total elements across nodes was unbudgeted (per-node cap only).
    let series = vec![0.0; 600_000];
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a","b"],"T":0.0,
        "I_syn":{"a":series.clone(),"b":series}})
    )
    .is_err());
    // Simulation work steps x (nodes + edges) was unbudgeted: trace cap
    // bounds steps x nodes only, dense adjacency multiplied work freely.
    let n = 500;
    let nodes: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    let mut adj = serde_json::Map::new();
    for i in 0..n {
        let nbs: Vec<_> = (0..n)
            .filter(|&j| j != i)
            .map(|j| json!([format!("n{j}"), 0.1]))
            .collect();
        adj.insert(format!("n{i}"), json!(nbs));
    }
    assert!(handle_op(
        "simulate",
        &json!({"node_order":nodes,"adj":adj,"dt":1.0,"T":100.0})
    )
    .is_err());
}
#[test]
fn exact_integer_magnitude82() {
    // Integers beyond 2^53 rounded silently through as_f64.
    assert!(handle_op("gates", &json!({"V":9007199254740993u64})).is_err());
    assert!(handle_op(
        "currents",
        &json!({"V":9007199254740993u64,"m":0.0,"h":0.0,"n":0.0})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},
        "adj_V":[[9007199254740993u64,1.0]],"I_syn":0.0})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a"],"T":0.0,
        "V0":{"a":9007199254740993u64}})
    )
    .is_err());
    assert!(handle_op(
        "build_linear",
        &json!({"n_compartments":2,
        "g_axial":9007199254740993u64})
    )
    .is_err());
}
#[test]
fn overflow_fallbacks_finite_results82() {
    // Axial sum overflowed to NaN under cancellation; total is ~0.
    let v = handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},
        "adj_V":[[1.7e308,1.0],[1.7e308,1.0],[-1.7e308,1.0],[-1.7e308,1.0]],
        "I_syn":0.0}),
    )
    .unwrap();
    let base = handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},
        "adj_V":[],"I_syn":0.0}),
    )
    .unwrap();
    assert!((v["V_new"].as_f64().unwrap() - base["V_new"].as_f64().unwrap()).abs() < 1e-9);
    // (V - E_Na) overflowed although g_Na makes the current finite (~2).
    let v = handle_op(
        "currents",
        &json!({"V":1e308,"m":1.0,"h":1.0,"n":0.0,
        "g_Na":1e-308,"E_Na":-1e308}),
    )
    .unwrap();
    assert!(
        (v["I_Na"].as_f64().unwrap() - 2.0).abs() < 1e-12,
        "{}",
        v["I_Na"]
    );
    // Genuine overflow still rejected.
    assert!(handle_op(
        "currents",
        &json!({"V":1e308,"m":1.0,"h":1.0,"n":0.0,
        "g_Na":1e308,"E_Na":-1e308})
    )
    .is_err());
    assert!(handle_op("gates", &json!({"V":-1e308})).is_err());
}
#[test]
fn absent_defaults_guard82() {
    // Absent optionals keep defaults; absent adj/V0/I_syn simulate fine.
    let v = handle_op(
        "simulate",
        &json!({"node_order":["a","b"],"dt":0.025,"T":0.05}),
    )
    .unwrap();
    assert_eq!(v["n_steps"], json!(2));
    let v = handle_op("build_linear", &json!({"n_compartments":0})).unwrap();
    assert_eq!(v["adj"], json!({}));
    let v = handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.05,"h":0.6,"n":0.32},
        "adj_V":[],"I_syn":0.0}),
    )
    .unwrap();
    assert!(v["V_new"].as_f64().unwrap().is_finite());
}
