use ref_katz::handle_op;
use serde_json::json;
fn dag() -> serde_json::Value {
    json!({"edges":[{"from":"a","to":"b"},{"from":"a","to":"c"},{"from":"b","to":"c"}]})
}
#[test]
fn valid_semantics_preserved() {
    // parallel edges sum weights; isolated explicit node kept; defaults
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"a","to":"b"}],
        "nodes":["a","b","iso"],"alpha":0.1}),
    )
    .unwrap();
    assert_eq!(o["beta"], json!(1.0));
    let get = |n: &str| {
        o["centrality"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["node"] == n)
            .unwrap()["katz"]
            .as_f64()
            .unwrap()
    };
    assert!((get("b") - 1.2).abs() < 1e-9);
    assert!((get("iso") - 1.0).abs() < 1e-9);
    // slow convergence is reported honestly, not faked
    let o = handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"}],"alpha":0.999999}),
    )
    .unwrap();
    assert_eq!(o["converged"], json!(false));
}
#[test]
fn unknown_fields_rejected() {
    let mut i = dag();
    i["alphaa"] = json!(0.5);
    assert!(handle_op("centrality", &i).is_err());
    let mut i = dag();
    i["alpha"] = json!("0.5");
    assert!(handle_op("spectral_radius", &i).is_err()); // mistyped, not ignored
    let mut i = dag();
    i["alpha"] = json!(0.5);
    i["beta"] = json!(1);
    assert!(handle_op("spectral_radius", &i).is_ok()); // established input shape
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b","weigth":2}]})
    )
    .is_err());
    assert!(handle_op("centrality", &json!([])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn node_identity_rejected() {
    for bad in ["", " ", " a", "a "] {
        assert!(
            handle_op("centrality", &json!({"edges":[{"from":bad,"to":"b"}]})).is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op(
                "centrality",
                &json!({"edges":[{"from":"a","to":"b"}],"nodes":[bad]})
            )
            .is_err(),
            "{bad:?}"
        );
    }
    // duplicate explicit nodes silently deduped
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":["a","a"]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let edges: Vec<_> = (0..100_001).map(|_| json!({"from":"a","to":"b"})).collect();
    assert!(handle_op("centrality", &json!({"edges":edges})).is_err());
    let nodes: Vec<_> = (0..100_001).map(|i| format!("n{i}")).collect();
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":nodes})
    )
    .is_err());
}
#[test]
fn numeric_overflow_not_null() {
    // parallel weight sum overflowed to inf; spectral emitted nulls
    assert!(handle_op(
        "spectral_radius",
        &json!({"edges":[
        {"from":"a","to":"b","weight":1e308},{"from":"a","to":"b","weight":1e308}]})
    )
    .is_err());
    // single huge weight: staged scaling keeps sigma finite and exact-ish, rho=0 (nilpotent)
    let o = handle_op(
        "spectral_radius",
        &json!({"edges":[{"from":"a","to":"b","weight":1e308}]}),
    )
    .unwrap();
    assert!((o["sigma_max"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-9);
    assert!(o["spectral_radius"].as_f64().unwrap() < 1e292);
    // beta overflow: katz values inf serialized as null
    let mut i = dag();
    i["alpha"] = json!(0.5);
    i["beta"] = json!(1.7e308);
    assert!(handle_op("centrality", &i).is_err());
}
#[test]
fn mistyped_fields_rejected() {
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b","weight":null}]})
    )
    .is_err());
    assert!(handle_op(
        "centrality",
        &json!({"edges":[{"from":"a","to":"b"}],"nodes":null})
    )
    .is_err());
    let mut i = dag();
    i["alpha"] = json!(null);
    assert!(handle_op("centrality", &i).is_err());
    assert!(handle_op("centrality", &json!({"edges":["a->b"]})).is_err());
}
