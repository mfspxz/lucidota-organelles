use ref_ga_ttt::handle_op;
use serde_json::json;

fn mv(n: i64, comps: serde_json::Value) -> serde_json::Value {
    json!({"n": n, "components": comps})
}

#[test]
fn product_exact() {
    // e0 * e1 = e01; reverse(e0)=e0; scalar(e0)=0.
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0], 1.0]])), "b": mv(2, json!([[[1], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["geometric"], mv(2, json!([[[0, 1], 1.0]])));
    assert_eq!(out["outer"], mv(2, json!([[[0, 1], 1.0]])));
    assert_eq!(out["reverse_a"], mv(2, json!([[[0], 1.0]])));
    assert_eq!(out["scalar_a"], json!(0.0));
    // e1 * e0 = -e01; e0 * e0 = 1.
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[1], 1.0]])), "b": mv(2, json!([[[0], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["geometric"], mv(2, json!([[[0, 1], -1.0]])));
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0], 1.0]])), "b": mv(2, json!([[[0], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["geometric"], mv(2, json!([[[], 1.0]])));
    assert_eq!(out["scalar_a"], json!(0.0));
    // reverse(e01) = -e01; scalar of 3 + e0 is 3.
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[], 3.0], [[0, 1], 1.0]])), "b": mv(2, json!([[[], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["reverse_a"], mv(2, json!([[[], 3.0], [[0, 1], -1.0]])));
    assert_eq!(out["scalar_a"], json!(3.0));
}

#[test]
fn mv_parse_strict() {
    let one = mv(2, json!([[[0], 1.0]]));
    // Unsorted blade [1,0] is not canonical; must not be a distinct key.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[1, 0], 1.0]])), "b": one})
    )
    .is_err());
    // Duplicate index inside a blade.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0, 0], 1.0]])), "b": one})
    )
    .is_err());
    // Index outside [0, n), negative index, negative n.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[2], 1.0]])), "b": one})
    )
    .is_err());
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[-1], 1.0]])), "b": one})
    )
    .is_err());
    assert!(handle_op("product", &json!({"a": mv(-1, json!([])), "b": one})).is_err());
    // Pair with extra elements.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0], 1.0, 99.0]])), "b": one})
    )
    .is_err());
    // Dimension mismatch between operands.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0], 1.0]])), "b": mv(3, json!([[[0], 1.0]]))})
    )
    .is_err());
    // Duplicate component entries sum (not overwrite): scalar 1+2=3.
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[], 1.0], [[], 2.0]])), "b": mv(2, json!([[[], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["scalar_a"], json!(3.0));
    // Coefficient overflow must reject, not emit JSON null.
    assert!(handle_op(
        "product",
        &json!({"a": mv(2, json!([[[0], 1e308]])), "b": mv(2, json!([[[0], 1e308]]))})
    )
    .is_err());
}

#[test]
fn apply_rotor_exact_and_strict() {
    let ident = mv(2, json!([[[], 1.0]]));
    let out = handle_op("apply_rotor", &json!({"R": ident, "x": [3.0, 4.0]})).unwrap();
    assert_eq!(out["rotated"], json!([3.0, 4.0]));
    // Unit bivector rotor e01 sandwich sends [1,0] -> [-1,0].
    let biv = mv(2, json!([[[0, 1], 1.0]]));
    let out = handle_op("apply_rotor", &json!({"R": biv, "x": [1.0, 0.0]})).unwrap();
    assert_eq!(out["rotated"], json!([-1.0, 0.0]));
    // Vector dimension must match rotor dimension.
    assert!(handle_op("apply_rotor", &json!({"R": ident, "x": [1.0, 2.0, 3.0]})).is_err());
    assert!(handle_op("apply_rotor", &json!({"R": ident, "x": []})).is_err());
    // Zero rotor is not a rotor; must not silently zero the vector.
    assert!(handle_op(
        "apply_rotor",
        &json!({"R": mv(2, json!([])), "x": [1.0, 2.0]})
    )
    .is_err());
}

#[test]
fn forward_exact() {
    // W=[[2,0],[0,1]], R=1, x=[1,0], eta_w=0.01, eta_r=0:
    // pred=[2,0], residual=[1,0], W_new[0][0]=2-0.01*2*1*1=1.98.
    let out = handle_op(
        "forward",
        &json!({"W": [[2.0, 0.0], [0.0, 1.0]], "R": mv(2, json!([[[], 1.0]])),
                "x": [1.0, 0.0], "eta_w": 0.01, "eta_r": 0.0}),
    )
    .unwrap();
    let w = out["W_new"].as_array().unwrap();
    assert!((w[0][0].as_f64().unwrap() - 1.98).abs() < 1e-12);
    assert_eq!(w[0][1], json!(0.0));
    assert_eq!(w[1], json!([0.0, 1.0]));
    assert_eq!(out["R_new"], mv(2, json!([[[], 1.0]])));
    // Identity W, zero residual: unchanged with default etas.
    let out = handle_op(
        "forward",
        &json!({"W": [[1.0, 0.0], [0.0, 1.0]], "R": mv(2, json!([[[], 1.0]])),
                "x": [1.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(out["W_new"], json!([[1.0, 0.0], [0.0, 1.0]]));
}

#[test]
fn forward_shape_strict_no_panic() {
    let ident = mv(2, json!([[[], 1.0]]));
    // Ragged W.
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0, 0.0], [0.0]], "R": ident, "x": [1.0, 0.0]})
    )
    .is_err());
    // x length != W row length (was silent zip truncation).
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0, 0.0], [0.0, 1.0]], "R": ident, "x": [1.0, 0.0, 5.0]})
    )
    .is_err());
    assert!(handle_op("forward", &json!({"W": [], "R": ident, "x": [1.0, 0.0]})).is_err());
    // Non-square W with d_out > d_in panicked on residual indexing;
    // with eta=0 the step is the identity on W.
    let out = handle_op(
        "forward",
        &json!({"W": [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0]], "R": ident,
                "x": [1.0, 2.0], "eta_w": 0.0, "eta_r": 0.0}),
    )
    .unwrap();
    assert_eq!(out["W_new"], json!([[1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]));
    // Huge eta overflow must reject, not emit JSON nulls.
    assert!(handle_op(
        "forward",
        &json!({"W": [[2.0, 0.0], [0.0, 1.0]], "R": ident, "x": [1.0, 0.0],
                "eta_w": 1e308, "eta_r": 0.0})
    )
    .is_err());
    // Mistyped eta already rejected (preserved).
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0, 0.0], [0.0, 1.0]], "R": ident, "x": [1.0, 0.0],
                "eta_w": "0.01"})
    )
    .is_err());
}

#[test]
fn residency_and_hybrid_strict() {
    let out = handle_op("residency", &json!({"gpu_total_mb": 4096})).unwrap();
    assert_eq!(out["decision"], json!("allow"));
    assert_eq!(out["headroom"], json!(1134));
    let out = handle_op("residency", &json!({"gpu_total_mb": 2000})).unwrap();
    assert_eq!(out["decision"], json!("defer"));
    assert_eq!(out["headroom"], json!(0));
    let out = handle_op(
        "residency",
        &json!({"gpu_total_mb": 2000, "include_gpu": false}),
    )
    .unwrap();
    assert_eq!(out["decision"], json!("allow"));
    assert_eq!(out["headroom"], json!(1134));
    // Absent gpu_total_mb defaults to 4096 (preserved).
    let out = handle_op("residency", &json!({})).unwrap();
    assert_eq!(out["decision"], json!("allow"));
    // Mistyped gpu_total_mb must not fail open to 4096/allow.
    assert!(handle_op("residency", &json!({"gpu_total_mb": "2000"})).is_err());
    assert!(handle_op("residency", &json!({"gpu_total_mb": -5})).is_err());
    assert!(handle_op(
        "residency",
        &json!({"gpu_total_mb": 2000, "include_gpu": "false"})
    )
    .is_err());
    // Hybrid exact: identity W/R over two steps, allow decision.
    let out = handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0, 0.0], [0.0, 1.0]],
                "W0": [[1.0, 0.0], [0.0, 1.0]], "R0": mv(2, json!([[[], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["H"], json!([[1.0, 0.0], [0.0, 1.0]]));
    assert_eq!(out["decision"], json!("allow"));
    // Hybrid mistyped gpu_total_mb must not fail open.
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0, 0.0]], "W0": [[1.0, 0.0], [0.0, 1.0]],
                "R0": mv(2, json!([[[], 1.0]])), "gpu_total_mb": "2000"})
    )
    .is_err());
    // Hybrid row of wrong length rejected via forward validation.
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0, 0.0, 9.0]], "W0": [[1.0, 0.0], [0.0, 1.0]],
                "R0": mv(2, json!([[[], 1.0]]))})
    )
    .is_err());
}
