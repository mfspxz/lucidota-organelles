use ref_ga_ttt::handle_op;
use serde_json::json;
fn mv(n: i64, comps: serde_json::Value) -> serde_json::Value {
    json!({"n": n, "components": comps})
}
fn ident() -> serde_json::Value {
    mv(2, json!([[[], 1.0]]))
}

#[test]
fn valid_semantics_preserved() {
    // Duplicate components sum (pre-existing tested semantics), defaults hold.
    let out = handle_op(
        "product",
        &json!({"a": mv(2, json!([[[], 1.0], [[], 2.0]])), "b": ident()}),
    )
    .unwrap();
    assert_eq!(out["scalar_a"], json!(3.0));
    let out = handle_op("residency", &json!({})).unwrap();
    assert_eq!(out["decision"], json!("allow"));
    let out = handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0,0.0]], "W0": [[1.0,0.0],[0.0,1.0]], "R0": ident()}),
    )
    .unwrap();
    assert_eq!(out["H"], json!([[1.0, 0.0]]));
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    // Typo'd optional eta silently fell back to default.
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0,0.0],[0.0,1.0]], "R": ident(), "x": [1.0,0.0], "eta_W": 0.5})
    )
    .is_err());
    assert!(handle_op("residency", &json!({"gpu_total_MB": 2000})).is_err());
    assert!(handle_op("product", &json!({"a": ident(), "b": ident(), "extra": 1})).is_err());
    // Extra field inside a multivector object.
    let mut bad = ident();
    bad["dim"] = json!(2);
    assert!(handle_op("product", &json!({"a": bad, "b": ident()})).is_err());
    assert!(handle_op(
        "apply_rotor",
        &json!({"R": ident(), "x": [1.0,0.0], "y": [0.0]})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0,0.0]], "W0": [[1.0,0.0],[0.0,1.0]], "R0": ident(), "steps": 1})
    )
    .is_err());
}

#[test]
fn non_object_and_shadowed_fields_rejected() {
    // Non-object residency input silently defaulted to allow/4096.
    assert!(handle_op("residency", &json!("x")).is_err());
    assert!(handle_op("residency", &json!([])).is_err());
    assert!(handle_op("forward", &json!([1, 2])).is_err());
    // gpu_total_mb mistyped but shadowed by include_gpu=false.
    assert!(handle_op(
        "residency",
        &json!({"gpu_total_mb": "2000", "include_gpu": false})
    )
    .is_err());
    assert!(handle_op(
        "residency",
        &json!({"gpu_total_mb": -5, "include_gpu": false})
    )
    .is_err());
}

#[test]
fn rotor_dimension_and_zero_rotor_checked_in_forward_hybrid() {
    // R dimension 3 with x/W dimension 2 was silently accepted.
    let r3 = mv(3, json!([[[], 1.0]]));
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0,0.0],[0.0,1.0]], "R": r3, "x": [1.0,0.0]})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0,0.0]], "W0": [[1.0,0.0],[0.0,1.0]], "R0": r3})
    )
    .is_err());
    // Zero rotor in forward/hybrid silently produced a zero rotor.
    let zero = mv(2, json!([]));
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0,0.0],[0.0,1.0]], "R": zero, "x": [1.0,0.0]})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0,0.0]], "W0": [[1.0,0.0],[0.0,1.0]], "R0": zero})
    )
    .is_err());
}

#[test]
fn negative_eta_and_neg_zero_outputs() {
    assert!(handle_op(
        "forward",
        &json!({"W": [[1.0,0.0],[0.0,1.0]], "R": ident(), "x": [1.0,0.0], "eta_w": -0.01})
    )
    .is_err());
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": [[1.0,0.0]], "W0": [[1.0,0.0],[0.0,1.0]], "R0": ident(), "eta_r": -1.0})
    )
    .is_err());
    // -0.0 must not leak into outputs.
    let out = handle_op("apply_rotor", &json!({"R": ident(), "x": [-0.0, 0.0]})).unwrap();
    assert_eq!(out["rotated"].to_string(), "[0.0,0.0]");
    let out = handle_op(
        "forward",
        &json!({"W": [[-0.0,0.0],[0.0,1.0]], "R": ident(), "x": [0.0,0.0], "eta_w": 0.0, "eta_r": 0.0}),
    )
    .unwrap();
    assert!(
        !out["W_new"].to_string().contains("-0.0"),
        "{}",
        out["W_new"]
    );
}

#[test]
fn unbounded_inputs_capped() {
    // W with 513 rows.
    let w: Vec<_> = (0..513).map(|_| json!([1.0, 0.0])).collect();
    assert!(handle_op("forward", &json!({"W": w, "R": ident(), "x": [1.0, 0.0]})).is_err());
    // x_seq with 10001 steps.
    let seq: Vec<_> = (0..10001).map(|_| json!([1.0, 0.0])).collect();
    assert!(handle_op(
        "hybrid",
        &json!({"x_seq": seq, "W0": [[1.0,0.0],[0.0,1.0]], "R0": ident()})
    )
    .is_err());
}
