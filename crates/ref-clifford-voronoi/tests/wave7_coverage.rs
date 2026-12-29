// Wave7 thin-coverage: ref-clifford-voronoi had 1 manifest test / 275 LOC.
use ref_clifford_voronoi::handle_op;
use serde_json::json;

fn mv(components: serde_json::Value) -> serde_json::Value {
    json!({"n": 2, "components": components})
}

#[test]
fn geometric_product_basis_rules() {
    // e1*e2 = e12; inner(e1,e2)=0; outer(e1,e2)=e12.
    let out = handle_op(
        "product",
        &json!({"a": mv(json!([[[1], 1.0]])), "b": mv(json!([[[2], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["geometric"]["components"], json!([[[1, 2], 1.0]]));
    assert_eq!(out["inner"]["components"], json!([]));
    assert_eq!(out["outer"]["components"], json!([[[1, 2], 1.0]]));
    // e2*e1 = -e12 (anticommutation).
    let rev = handle_op(
        "product",
        &json!({"a": mv(json!([[[2], 1.0]])), "b": mv(json!([[[1], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(rev["geometric"]["components"], json!([[[1, 2], -1.0]]));
    // e1*e1 = 1 (Cl(n,0) signature).
    let sq = handle_op(
        "product",
        &json!({"a": mv(json!([[[1], 1.0]])), "b": mv(json!([[[1], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(sq["geometric"]["components"], json!([[[], 1.0]]));
    assert_eq!(sq["inner"]["components"], json!([[[], 1.0]]));
    // e12*e12 = -1 (wave7 regression: was -e1, rotate was identity).
    let biv = handle_op(
        "product",
        &json!({"a": mv(json!([[[1, 2], 1.0]])),
                "b": mv(json!([[[1, 2], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(biv["geometric"]["components"], json!([[[], -1.0]]));
    assert_eq!(sq["outer"]["components"], json!([]));
}

#[test]
fn product_cancellation_reverse_grade_scalar() {
    // (1+e1)(1-e1) = 0 exactly.
    let out = handle_op(
        "product",
        &json!({"a": mv(json!([[[], 1.0], [[1], 1.0]])),
                "b": mv(json!([[[], 1.0], [[1], -1.0]])),
                "grade": 1}),
    )
    .unwrap();
    assert_eq!(out["geometric"]["components"], json!([]));
    assert_eq!(out["scalar_a"], 1.0);
    assert_eq!(out["grade_a"]["components"], json!([[[1], 1.0]]));
    // Reverse flips grade-2 sign, keeps grade-1.
    let r = handle_op(
        "product",
        &json!({"a": mv(json!([[[1], 2.0], [[1, 2], 3.0]])),
                "b": mv(json!([[[], 1.0]])), "grade": 2}),
    )
    .unwrap();
    assert_eq!(
        r["reverse_a"]["components"],
        json!([[[1], 2.0], [[1, 2], -3.0]])
    );
    assert_eq!(r["grade_a"]["components"], json!([[[1, 2], 3.0]]));
}

#[test]
fn distance_exact_and_nearest_tie_first() {
    let out = handle_op(
        "distance",
        &json!({"point": [0, 0], "seeds": [[3, 4], [1, 0]]}),
    )
    .unwrap();
    assert_eq!(out["distances"], json!([5.0, 1.0]));
    assert_eq!(out["nearest"], 1);
    let tie = handle_op(
        "distance",
        &json!({"point": [0, 0], "seeds": [[1, 0], [-1, 0]]}),
    )
    .unwrap();
    assert_eq!(tie["nearest"], 0);
    assert!(handle_op("distance", &json!({"point": [0, 0], "seeds": []})).is_err());
}

#[test]
fn partition_voronoi_regions() {
    let out = handle_op(
        "partition",
        &json!({"points": [[0, 0], [10, 0], [1, 1], [9, 1]],
                "seeds": [[0, 0], [10, 0]]}),
    )
    .unwrap();
    assert_eq!(
        out["regions"],
        json!([[[0.0, 0.0], [1.0, 1.0]], [[10.0, 0.0], [9.0, 1.0]]])
    );
}

#[test]
fn rotate_quarter_and_half_turn() {
    let q = handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [0, 1],
                "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    let (x, y) = (
        q["rotated"][0].as_f64().unwrap(),
        q["rotated"][1].as_f64().unwrap(),
    );
    assert!(x.abs() < 1e-12 && (y - 1.0).abs() < 1e-12, "{x} {y}");
    let h = handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [0, 1], "angle": std::f64::consts::PI}),
    )
    .unwrap();
    let (x, y) = (
        h["rotated"][0].as_f64().unwrap(),
        h["rotated"][1].as_f64().unwrap(),
    );
    assert!((x + 1.0).abs() < 1e-12 && y.abs() < 1e-12, "{x} {y}");
    // Rotation preserves length for a non-unit vector.
    let r = handle_op(
        "rotate",
        &json!({"v": [3, 4], "target": [0, 1], "angle": 0.7}),
    )
    .unwrap();
    let (x, y) = (
        r["rotated"][0].as_f64().unwrap(),
        r["rotated"][1].as_f64().unwrap(),
    );
    assert!(((x * x + y * y).sqrt() - 5.0).abs() < 1e-12);
}

#[test]
fn rotate_parallel_target_unchanged_and_errors() {
    // Outer product empty when v parallel target -> identity.
    let out = handle_op(
        "rotate",
        &json!({"v": [2, 0], "target": [5, 0], "angle": 1.0}),
    )
    .unwrap();
    assert_eq!(out["rotated"], json!([2.0, 0.0]));
    assert!(handle_op("nope", &json!({})).is_err());
    assert!(handle_op("distance", &json!({"point": [0], "seeds": [[0, 0]]})).is_err());
}
