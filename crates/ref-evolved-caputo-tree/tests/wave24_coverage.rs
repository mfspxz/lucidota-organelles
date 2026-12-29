use ref_evolved_caputo_tree::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, want: f64, tol: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < tol, "{v} vs {want}");
}
fn tree() -> serde_json::Value {
    json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 8]},
           "edge_sequence": [["r", "a"], ["a", "b"]], "root": "r"})
}

#[test]
fn gamma_exact_and_poles_rejected() {
    approx(
        &handle_op("gamma", &json!({"z": 0.5})).unwrap()["gamma"],
        1.7724538509055159,
        1e-12,
    );
    approx(
        &handle_op("gamma", &json!({"z": 5})).unwrap()["gamma"],
        24.0,
        1e-9,
    );
    approx(
        &handle_op("gamma", &json!({"z": 1.5})).unwrap()["gamma"],
        0.886226925452758,
        1e-12,
    );
    for z in [0.0, -1.0, -2.0, 1e308] {
        assert!(handle_op("gamma", &json!({"z": z})).is_err(), "z={z}");
    }
    assert!(handle_op("gamma", &json!({"z": "1"})).is_err());
}

#[test]
fn weights_exact_and_bounds() {
    let out = handle_op("weights", &json!({"num_steps": 4, "alpha": 1})).unwrap();
    assert_eq!(out["weights"], json!([0.25, 0.25, 0.25, 0.25]));
    let out = handle_op("weights", &json!({"num_steps": 3, "alpha": 0.5})).unwrap();
    let w = out["weights"].as_array().unwrap();
    approx(&w[0], 7.071055740818271e-07, 1e-15);
    approx(&w[2], 0.999998292896133, 1e-15);
    assert_eq!(
        handle_op("weights", &json!({"num_steps": 0, "alpha": 0.5})).unwrap()["weights"],
        json!([])
    );
    for bad in [
        json!({"num_steps": 3, "alpha": 0}),
        json!({"num_steps": 3, "alpha": 1.5}),
        json!({"num_steps": 10000000, "alpha": 0.5}),
        json!({"num_steps": 2.5, "alpha": 0.5}),
        json!({"num_steps": "3", "alpha": 0.5}),
        json!({"num_steps": -1, "alpha": 0.5}),
    ] {
        assert!(handle_op("weights", &bad).is_err(), "{bad}");
    }
}

#[test]
fn contributions_and_cost_exact() {
    let out = handle_op("contributions", &tree()).unwrap();
    assert_eq!(out["material"], json!([5.0, 5.0]));
    assert_eq!(out["path"], json!([1.0, 3.0]));
    let mut t = tree();
    t["alpha"] = json!(1);
    approx(&handle_op("cost", &t).unwrap()["cost"], 7.0, 1e-12);
    // Absent path_weight defaults to 0.2 (preserved); explicit 0 zeroes path.
    let mut t = tree();
    t["path_weight"] = json!(0);
    assert_eq!(
        handle_op("contributions", &t).unwrap()["path"],
        json!([0.0, 0.0])
    );
}

#[test]
fn contributions_reject_malformed() {
    let mut t = tree();
    t["root"] = json!("zzz");
    assert!(handle_op("contributions", &t).is_err(), "root not in nodes");
    let mut t = tree();
    t["root"] = json!("  ");
    assert!(handle_op("contributions", &t).is_err(), "blank root");
    let mut t = tree();
    t["edge_sequence"] = json!([["r", "a", "b"]]);
    assert!(
        handle_op("contributions", &t).is_err(),
        "edge extra element"
    );
    let mut t = tree();
    t["edge_sequence"] = json!([["r", 42]]);
    assert!(
        handle_op("contributions", &t).is_err(),
        "edge endpoint mistype"
    );
    let mut t = tree();
    t["edge_sequence"] = json!([["r", "r"]]);
    assert!(handle_op("contributions", &t).is_err(), "self loop");
    let mut t = tree();
    t["edge_sequence"] = json!([["r", "nope"]]);
    assert!(handle_op("contributions", &t).is_err(), "unknown node");
    let mut t = tree();
    t["path_weight"] = json!(-0.5);
    assert!(
        handle_op("contributions", &t).is_err(),
        "negative path_weight"
    );
    let t = json!({"nodes": {"r": [1.7e308, 0], "a": [-1.7e308, 0]},
                   "edge_sequence": [["r", "a"]], "root": "r"});
    assert!(
        handle_op("contributions", &t).is_err(),
        "coordinate overflow"
    );
}

#[test]
fn derivative_exact() {
    let out = handle_op("derivative", &json!({"values": [0, 1, 2], "alpha": 0.5})).unwrap();
    let d = out["derivative"].as_array().unwrap();
    approx(&d[0], 0.0, 1e-12);
    approx(&d[1], -564189.0193581728, 1e-3);
    approx(&d[2], -564189.184605476, 1e-3);
    // Order-1 Caputo is the ordinary first difference (not all zeros).
    let out = handle_op("derivative", &json!({"values": [0, 1, 3], "alpha": 1})).unwrap();
    assert_eq!(out["derivative"], json!([0.0, 1.0, 2.0]));
    let out = handle_op(
        "derivative",
        &json!({"values": [0, 1, 3], "alpha": 1, "dt": 2}),
    )
    .unwrap();
    assert_eq!(out["derivative"], json!([0.0, 0.5, 1.0]));
    assert_eq!(
        handle_op("derivative", &json!({"values": [], "alpha": 0.5})).unwrap()["derivative"],
        json!([])
    );
}

#[test]
fn derivative_reject_malformed() {
    for bad in [
        json!({"values": [0, 1], "alpha": 0.5, "dt": 0}),
        json!({"values": [0, 1], "alpha": 0.5, "dt": -1}),
        json!({"values": [0, 1], "alpha": 0.5, "window_size": "2"}),
        json!({"values": [0, 1], "alpha": 0.5, "window_size": 2.5}),
        json!({"values": [0, 1], "alpha": 0.5, "window_size": 0}),
        json!({"values": [0, 1e308, -1e308], "alpha": 0.5}),
        json!({"values": [0, 1], "alpha": "0.5"}),
    ] {
        assert!(handle_op("derivative", &bad).is_err(), "{bad}");
    }
    assert!(handle_op(
        "derivative",
        &json!({"values": [0, 1, 2], "alpha": 0.5, "window_size": 1})
    )
    .is_ok());
}
