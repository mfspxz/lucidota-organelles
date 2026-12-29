use ref_ttt_linear::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn mat_approx(v: &serde_json::Value, want: &[[f64; 2]; 2]) {
    for (i, row) in want.iter().enumerate() {
        for (j, w) in row.iter().enumerate() {
            approx(v[i][j].as_f64().unwrap(), *w);
        }
    }
}

#[test]
fn loss_grad_exact() {
    // W x = [3, 7]; residual vs x = [2, 6]; loss 4 + 36 = 40.
    let loss = handle_op("loss", &json!({"W": [[1, 2], [3, 4]], "x": [1, 1]})).unwrap();
    approx(loss["loss"].as_f64().unwrap(), 40.0);
    let grad = handle_op("grad", &json!({"W": [[1, 2], [3, 4]], "x": [1, 1]})).unwrap();
    mat_approx(&grad["grad"], &[[4.0, 4.0], [12.0, 12.0]]);
}

#[test]
fn step_forward_exact() {
    let step = handle_op(
        "step",
        &json!({"W": [[1, 2], [3, 4]], "x": [1, 1], "eta": 0.01}),
    )
    .unwrap();
    mat_approx(&step["W"], &[[0.96, 1.96], [2.88, 3.88]]);
    let fwd = handle_op(
        "forward",
        &json!({"W": [[1, 2], [3, 4]], "x": [1, 1], "eta": 0.01}),
    )
    .unwrap();
    mat_approx(&fwd["W"], &[[0.96, 1.96], [2.88, 3.88]]);
    approx(fwd["h"][0].as_f64().unwrap(), 2.92);
    approx(fwd["h"][1].as_f64().unwrap(), 6.76);
}

#[test]
fn sequence_exact() {
    // W0 = 0, eta = 0.01: after [1,2] W = [[.02,.04],[.04,.08]], h = [.1,.2];
    // after [3,4] W and h as computed independently.
    let out = handle_op(
        "sequence",
        &json!({"W0": [[0, 0], [0, 0]], "x_seq": [[1, 2], [3, 4]], "eta": 0.01}),
    )
    .unwrap();
    approx(out["H"][0][0].as_f64().unwrap(), 0.1);
    approx(out["H"][0][1].as_f64().unwrap(), 0.2);
    approx(out["H"][1][0].as_f64().unwrap(), 1.61);
    approx(out["H"][1][1].as_f64().unwrap(), 2.22);
    mat_approx(&out["W_final"], &[[0.1868, 0.2624], [0.2536, 0.3648]]);
}

#[test]
fn target_and_default_eta_exact() {
    // Target equals prediction: zero residual, zero loss/grad, W unchanged.
    let loss = handle_op(
        "loss",
        &json!({"W": [[1, 2], [3, 4]], "x": [1, 1], "target": [3, 7]}),
    )
    .unwrap();
    approx(loss["loss"].as_f64().unwrap(), 0.0);
    let step = handle_op(
        "step",
        &json!({"W": [[1, 2], [3, 4]], "x": [1, 1], "target": [3, 7], "eta": 0.5}),
    )
    .unwrap();
    mat_approx(&step["W"], &[[1.0, 2.0], [3.0, 4.0]]);
    // Default eta is 0.01.
    let dflt = handle_op("step", &json!({"W": [[1, 2], [3, 4]], "x": [1, 1]})).unwrap();
    mat_approx(&dflt["W"], &[[0.96, 1.96], [2.88, 3.88]]);
}

#[test]
fn shape_malformed_rejected() {
    for op in ["loss", "grad", "step", "forward"] {
        for bad in [
            json!({"W": [[1, 2], [3]], "x": [1, 1]}), // ragged W
            json!({"W": [[1, 2, 3]], "x": [1, 1]}),   // row longer than x
            json!({"W": [[1]], "x": [1, 1]}),         // row shorter than x
            json!({"W": [[1, 2]], "x": [1, 1]}),      // non-square, no target
            json!({"W": [], "x": [1]}),               // empty W
            json!({"W": [[]], "x": []}),              // empty x
            json!({"W": [[1, 2]], "x": [1, "a"]}),
            json!({"W": [[1, 2], [3, 4]], "x": [1, 1], "target": [1]}),
            json!({"W": [[1, 2]], "x": [1, 1], "target": [1, 2]}),
            json!({"W": [[1, 2]], "x": [1, 1], "target": "x"}),
            json!({"W": [[1, 2]], "x": [1, 1], "target": ["a"]}),
            json!({"W": [[1, 2]], "x": [1, 1], "eta": -0.01}),
            json!({"W": [[1, 2]], "x": [1, 1], "eta": "0.01"}),
            json!({"x": [1]}),
            json!({"W": [[1]]}),
        ] {
            assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
        }
    }
    for bad in [
        json!({"W0": [[0, 0], [0, 0]], "x_seq": []}),
        json!({"W0": [[0, 0], [0]], "x_seq": [[1, 2]]}),
        json!({"W0": [[0, 0], [0, 0]], "x_seq": [[1, 2], [3]]}),
        json!({"W0": [[0, 0]], "x_seq": [[1, 2, 3]]}),
        json!({"W0": [], "x_seq": [[1]]}),
        json!({"W0": [[0]], "x_seq": [[1]], "eta": -1}),
    ] {
        assert!(handle_op("sequence", &bad).is_err(), "{bad}");
    }
}

#[test]
fn overflow_and_unknown_rejected() {
    // Finite inputs whose arithmetic overflows must not emit JSON null.
    for (op, bad) in [
        ("loss", json!({"W": [[1e308]], "x": [10]})),
        ("grad", json!({"W": [[1e308]], "x": [10]})),
        (
            "step",
            json!({"W": [[1]], "x": [1], "eta": 1e308, "target": [1e308]}),
        ),
        ("forward", json!({"W": [[1e308]], "x": [10]})),
        ("sequence", json!({"W0": [[1e308]], "x_seq": [[10]]})),
        ("loss", json!({"W": [[1e200]], "x": [1e200]})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
    assert!(handle_op("init", &json!({})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
