use ref_dendritic::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("simulate", &json!({"node_order":["a"],"T":0.0})).unwrap();
    assert_eq!(r["n_steps"], 0);
    assert_eq!(r["V_traces"]["a"], json!([-65.0]));
    let r = handle_op("build_linear", &json!({"n_compartments":0})).unwrap();
    assert_eq!(r["adj"], json!({}));
    assert!(handle_op("currents", &json!({"V":-65.0,"m":0.05,"h":0.6,"n":0.32})).is_ok());
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op(
        "currents",
        &json!({"V":-65.0,"m":0.05,"h":0.6,"n":0.32,"g_Naa":1.0})
    )
    .is_err());
    assert!(handle_op("gates", &json!({"V":-65.0,"bogus":1})).is_err());
    assert!(handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0,"x":1.0},"adj_V":[],"I_syn":0.0})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},"adj_V":[],"I_syn":0.0,"dtt":0.1})
    )
    .is_err());
    assert!(handle_op("simulate", &json!({"node_order":["a"],"bogus":1})).is_err());
    assert!(handle_op("build_linear", &json!({"n_compartments":2,"g_axia":0.1})).is_err());
    assert!(handle_op("gates", &json!([1])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"V":"x"})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn simulate_node_identities_strict() {
    // Typo'd node keys in V0/I_syn/adj were silently ignored (defaults used).
    for patch in [
        json!({"V0":{"aa":-50.0}}),
        json!({"I_syn":{"aa":[1.0]}}),
        json!({"adj":{"aa":[]}}),
        json!({"node_order":[" a"]}),
        json!({"adj":{"a":[["a",0.1]]}}),
        json!({"node_order":["a","b"],"adj":{"a":[["b",0.1],["b",0.2]],"b":[]}}),
    ] {
        let mut v = json!({"node_order":["a"],"dt":0.025,"T":0.025});
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(handle_op("simulate", &v).is_err(), "{patch}");
    }
}
#[test]
fn mistyped_beyond_horizon_not_ignored() {
    // I_syn entries past n_steps were never read, mistypes included.
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a"],"I_syn":{"a":[0.0,"x"]},"dt":0.025,"T":0.025})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"node_order":["a"],"I_syn":{"a":[0.0,null]},"dt":0.025,"T":0.0})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_and_trace_work_capped() {
    let adj: Vec<_> = (0..100_001).map(|_| json!([-55.0, 0.1])).collect();
    assert!(handle_op(
        "step",
        &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},"adj_V":adj,"I_syn":0.0})
    )
    .is_err());
    let nodes: Vec<_> = (0..100_001).map(|i| format!("n{i}")).collect();
    assert!(handle_op("simulate", &json!({"node_order":nodes,"T":0.0})).is_err());
    // Trace elements: 101 nodes x 10001 trace points > 1_000_000 cap.
    let nodes: Vec<_> = (0..101).map(|i| format!("n{i}")).collect();
    assert!(handle_op(
        "simulate",
        &json!({"node_order":nodes,"dt":0.025,"T":250.0})
    )
    .is_err());
}
#[test]
fn negative_zero_outputs_normalized() {
    let r = handle_op("currents", &json!({"V":50.0,"m":0.0,"h":1.0,"n":0.0})).unwrap();
    for k in ["I_Na", "I_K"] {
        let v = r[k].as_f64().unwrap();
        assert_eq!(v, 0.0);
        assert!(v.is_sign_positive(), "{k} -0.0");
    }
    let r = handle_op("build_linear", &json!({"n_compartments":2,"g_axial":-0.0})).unwrap();
    let g = r["adj"]["0"][0][1].as_f64().unwrap();
    assert!(g.is_sign_positive(), "g_axial -0.0 passthrough");
}
