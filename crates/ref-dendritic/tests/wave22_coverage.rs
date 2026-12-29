use ref_dendritic::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn currents_exact() {
    // 120*0.05^3*0.6*(-115) = -1.035; 36*0.32^4*12 = 4.52984832;
    // 0.3*(-65+54.4) = -3.18. Independently computed.
    let out = handle_op(
        "currents",
        &json!({"V": -65.0, "m": 0.05, "h": 0.6, "n": 0.32}),
    )
    .unwrap();
    approx(out["I_Na"].as_f64().unwrap(), -1.035);
    approx(out["I_K"].as_f64().unwrap(), 4.52984832);
    approx(out["I_L"].as_f64().unwrap(), -3.18);
    let rev = handle_op(
        "currents",
        &json!({"V": 50.0, "m": 1.0, "h": 1.0, "n": 0.0}),
    )
    .unwrap();
    approx(rev["I_Na"].as_f64().unwrap(), 0.0);
    approx(rev["I_K"].as_f64().unwrap(), 0.0);
    approx(rev["I_L"].as_f64().unwrap(), 31.32);
}

#[test]
fn gates_exact() {
    let out = handle_op("gates", &json!({"V": -65.0})).unwrap();
    approx(out["alpha_m"].as_f64().unwrap(), 0.22356372458463003);
    approx(out["beta_m"].as_f64().unwrap(), 4.0);
    approx(out["alpha_h"].as_f64().unwrap(), 0.07);
    approx(out["beta_h"].as_f64().unwrap(), 0.04742587317756678);
    approx(out["alpha_n"].as_f64().unwrap(), 0.05819767068693265);
    approx(out["beta_n"].as_f64().unwrap(), 0.125);
    // Removable singularities take their limit values.
    let m_sing = handle_op("gates", &json!({"V": -40.0})).unwrap();
    approx(m_sing["alpha_m"].as_f64().unwrap(), 1.0);
    let n_sing = handle_op("gates", &json!({"V": -55.0})).unwrap();
    approx(n_sing["alpha_n"].as_f64().unwrap(), 0.1);
}

#[test]
fn step_exact() {
    // m=h=n=0, no axial/synaptic current, E_L=-65: dv=0, V stays -65;
    // gating rises by dt*alpha: m 0.025*0.22356372, h 0.025*0.07,
    // n 0.025*0.05819767.
    let out = handle_op(
        "step",
        &json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
                "adj_V": [], "I_syn": 0.0}),
    )
    .unwrap();
    approx(out["V_new"].as_f64().unwrap(), -65.0);
    approx(out["gating"]["m"].as_f64().unwrap(), 0.005589093114615751);
    approx(out["gating"]["h"].as_f64().unwrap(), 0.00175);
    approx(out["gating"]["n"].as_f64().unwrap(), 0.0014549417671733163);
    // Axial: g*(Vj-V) = 0.1*10 = 1 -> V_new = -65 + 0.025*1.
    let axial = handle_op(
        "step",
        &json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
                "adj_V": [[-55.0, 0.1]], "I_syn": 0.0}),
    )
    .unwrap();
    approx(axial["V_new"].as_f64().unwrap(), -64.975);
}

#[test]
fn simulate_and_build_linear_exact() {
    let lin = handle_op(
        "build_linear",
        &json!({"n_compartments": 3, "g_axial": 0.1}),
    )
    .unwrap();
    assert_eq!(lin["adj"]["0"], json!([[1, 0.1]]));
    assert_eq!(lin["adj"]["1"], json!([[0, 0.1], [2, 0.1]]));
    assert_eq!(lin["adj"]["2"], json!([[1, 0.1]]));
    let one = handle_op("build_linear", &json!({"n_compartments": 1})).unwrap();
    assert_eq!(one["adj"]["0"], json!([]));
    // Steady-state gating at -65, dt=0.025, T=0.05: 2 steps, trace len 3.
    // Independent HH replication: -65 -> -65.07949190727044 -> -65.15763790993536.
    let sim = handle_op(
        "simulate",
        &json!({"node_order": ["a"], "adj": {"a": []},
                "V0": {"a": -65.0}, "I_syn": {"a": [0.0, 0.0]},
                "dt": 0.025, "T": 0.05}),
    )
    .unwrap();
    assert_eq!(sim["n_steps"], json!(2));
    let trace = sim["V_traces"]["a"].as_array().unwrap();
    assert_eq!(trace.len(), 3);
    approx(trace[0].as_f64().unwrap(), -65.0);
    approx(trace[1].as_f64().unwrap(), -65.07949190727044);
    approx(trace[2].as_f64().unwrap(), -65.15763790993536);
}

#[test]
fn malformed_currents_gates_step_rejected() {
    for bad in [
        json!({"V": -65.0, "m": 2.0, "h": 0.6, "n": 0.32}),
        json!({"V": -65.0, "m": 0.05, "h": -0.1, "n": 0.32}),
        json!({"V": -65.0, "m": 0.05, "h": 0.6, "n": 1.1}),
        json!({"V": -65.0, "m": 0.05, "h": 0.6, "n": 0.32, "g_Na": -1.0}),
        json!({"V": 1e308, "m": 1.0, "h": 1.0, "n": 1.0}),
    ] {
        assert!(handle_op("currents", &bad).is_err(), "{bad}");
    }
    // exp overflow at extreme negative V must not emit inf/NaN as null.
    assert!(handle_op("gates", &json!({"V": -1e308})).is_err());
    for bad in [
        json!({"V": -65.0, "gating": {"m": 2.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [[-55.0, -0.1]], "I_syn": 0.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [[-55.0, 0.1, 9.0]], "I_syn": 0.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0, "C_m": 0.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0, "C_m": -1.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0, "dt": 0.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0, "dt": -0.025}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 0.0, "g_L": -1.0}),
        json!({"V": -65.0, "gating": {"m": 0.0, "h": 0.0, "n": 0.0},
               "adj_V": [], "I_syn": 1e308, "dt": 1e308}),
    ] {
        assert!(handle_op("step", &bad).is_err(), "{bad}");
    }
}

#[test]
fn malformed_simulate_and_build_rejected() {
    let base = |patch: serde_json::Value| {
        let mut v = json!({"node_order": ["a", "b"],
            "adj": {"a": [["b", 0.1]], "b": [["a", 0.1]]},
            "V0": {"a": -65.0, "b": -65.0},
            "I_syn": {"a": [0.0], "b": [0.0]}, "dt": 0.025, "T": 0.025});
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        v
    };
    for bad in [
        base(json!({"node_order": ["a", "a"]})),
        base(json!({"node_order": ["a", ""]})),
        base(json!({"node_order": []})),
        base(json!({"V0": {"a": "x", "b": -65.0}})),
        // Unknown neighbour must error, not panic on map indexing.
        base(json!({"adj": {"a": [["ghost", 0.1]], "b": []}})),
        base(json!({"adj": {"a": "x", "b": []}})),
        base(json!({"adj": {"a": [["b", "x"]], "b": []}})),
        base(json!({"adj": {"a": [["b", -0.1]], "b": []}})),
        base(json!({"I_syn": {"a": ["x"], "b": [0.0]}})),
        base(json!({"dt": -0.025})),
        base(json!({"T": -5.0})),
    ] {
        assert!(handle_op("simulate", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"n_compartments": -1}),
        json!({"n_compartments": 100001}),
        json!({"n_compartments": 3, "g_axial": -0.1}),
        json!({"n_compartments": "3"}),
    ] {
        assert!(handle_op("build_linear", &bad).is_err(), "{bad}");
    }
}
