use ref_katz::{handle_op, manifest};
use serde_json::json;
fn dag() -> serde_json::Value {
    json!({"edges":[{"from":"a","to":"b"},{"from":"a","to":"c"},{"from":"b","to":"c"}]})
}
#[test]
fn valid_semantics_preserved74() {
    let mut i = dag();
    i["alpha"] = json!(0.5);
    let o = handle_op("centrality", &i).unwrap();
    assert_eq!(o["beta"], json!(1.0));
    assert_eq!(o["converged"], json!(true));
    let top = &o["centrality"][0];
    assert_eq!(top["node"], json!("c"));
    assert!((top["katz"].as_f64().unwrap() - 2.25).abs() < 1e-9);
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    for c in m["contracts"].as_array().unwrap() {
        for k in ["edges", "nodes", "alpha", "beta"] {
            assert!(
                c["input_schema"]["properties"].get(k).is_some(),
                "{} {k}",
                c["op"]
            );
        }
    }
}
#[test]
fn identity_and_echo_bounds74() {
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"x".repeat(4097),"to":"b"}]})
    )
    .is_err());
    assert!(handle_op("centrality", &json!({"edges":[{"from":"a\nb","to":"b"}]})).is_err());
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":["a\tb"]})
    )
    .is_err());
    let mut inp = dag();
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("centrality", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn exact_and_optional_first74() {
    let mut i = dag();
    i["beta"] = json!(9007199254740993u64);
    assert!(handle_op("centrality", &i).is_err());
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b","weight":9007199254740993u64}]})
    )
    .is_err());
    let e = handle_op("centrality", &json!({"edges":[],"alpha":"x"})).unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
    let e = handle_op("centrality", &json!({"edges":[],"nodes":"x"})).unwrap_err();
    assert!(e.message.contains("nodes"), "{}", e.message);
    let e = handle_op("centrality", &json!({"edges":[],"beta":"x"})).unwrap_err();
    assert!(e.message.contains("beta"), "{}", e.message);
}
#[test]
fn scale_invariant_convergence74() {
    // absolute residual stopped after 1 iteration at tiny beta: x=1.5e-300, true 2e-300
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":0.5,"beta":1e-300}),
    )
    .unwrap();
    let v = o["centrality"][0]["katz"].as_f64().unwrap();
    assert!((v / 2e-300 - 1.0).abs() < 1e-9, "{v}");
    assert_eq!(o["converged"], json!(true));
    // absolute residual unreachable at huge beta: 100k iterations, converged=false
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":0.5,"beta":1e30}),
    )
    .unwrap();
    assert_eq!(o["converged"], json!(true));
    assert!(o["iterations"].as_u64().unwrap() < 1000);
    let v = o["centrality"][0]["katz"].as_f64().unwrap();
    assert!((v / 2e30 - 1.0).abs() < 1e-9, "{v}");
}
#[test]
fn guard_property74() {
    let o = handle_op(
        "spectral_radius",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"c"},{"from":"c","to":"a"}]}),
    )
    .unwrap();
    assert!((o["spectral_radius"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":1.0})
    )
    .is_err());
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":0.999999}),
    )
    .unwrap();
    assert_eq!(o["converged"], json!(false));
    // parallel edges sum, isolated node kept, absent weight defaults 1
    let o = handle_op("centrality", &json!({"edges":[{"from":"a","to":"b"},{"from":"a","to":"b"}],"nodes":["a","b","iso"],"alpha":0.1})).unwrap();
    assert_eq!(o["centrality"].as_array().unwrap().len(), 3);
}
