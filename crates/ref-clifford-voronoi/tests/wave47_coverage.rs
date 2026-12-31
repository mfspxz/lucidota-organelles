use ref_clifford_voronoi::handle_op;
use serde_json::json;
fn mv(c: serde_json::Value) -> serde_json::Value {
    json!({"n": 2, "components": c})
}
#[test]
fn unknown_fields_typos_and_grade_mistype_rejected() {
    let a = mv(json!([[[1], 1.0]]));
    assert!(handle_op("product", &json!({"a": a, "b": a, "bogus": 1})).is_err());
    assert!(
        handle_op("product", &json!({"a": a, "b": a, "gradee": 2})).is_err(),
        "typo grade silently defaulted"
    );
    assert!(handle_op("distance", &json!([0, 0])).is_err(), "non-object");
    // grade present but mistyped/out-of-range must not silently become 1.
    for g in [json!("2"), json!(2.5), json!(-1), json!(null)] {
        assert!(
            handle_op("product", &json!({"a": a, "b": a, "grade": g})).is_err(),
            "grade {g} silently ignored"
        );
    }
    // Extra field inside mv object.
    let bad = json!({"n": 2, "components": [[[1], 1.0]], "bogus": 1});
    assert!(handle_op("product", &json!({"a": bad, "b": a})).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("productt", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn blade_identity_defects_rejected() {
    let one = mv(json!([[[1], 1.0]]));
    for comps in [
        json!([[[2, 1], 1.0]]),          // unsorted blade
        json!([[[1, 1], 1.0]]),          // duplicate index in blade
        json!([[[3], 1.0]]),             // index > n
        json!([[[0], 1.0]]),             // zero index
        json!([[[-1], 1.0]]),            // negative index
        json!([[[1], 1.0], [[1], 2.0]]), // duplicate blade overwrote coef
        json!([[[1], 1.0, 9.0]]),        // pair with extra element ignored
    ] {
        assert!(
            handle_op("product", &json!({"a": mv(comps.clone()), "b": one})).is_err(),
            "components {comps} accepted"
        );
    }
    // n itself invalid.
    for n in [json!(-1), json!(0), json!(2.5), json!("2")] {
        let bad = json!({"n": n, "components": [[[1], 1.0]]});
        assert!(
            handle_op("product", &json!({"a": bad, "b": one})).is_err(),
            "n={n} accepted"
        );
    }
}
#[test]
fn unbounded_inputs_capped() {
    let many: Vec<_> = (0..100_001).map(|_| json!([[1], 1.0])).collect();
    let big = json!({"n": 2, "components": many});
    let one = mv(json!([[[1], 1.0]]));
    assert!(handle_op("product", &json!({"a": big, "b": one})).is_err());
    let seeds: Vec<_> = (0..100_001).map(|_| json!([0, 0])).collect();
    assert!(handle_op("distance", &json!({"point": [0, 0], "seeds": seeds})).is_err());
    // Partition work points*seeds > 10M.
    let points: Vec<_> = (0..4_000).map(|_| json!([0, 0])).collect();
    let seeds: Vec<_> = (0..4_000).map(|_| json!([1, 1])).collect();
    assert!(handle_op("partition", &json!({"points": points, "seeds": seeds})).is_err());
}
#[test]
fn overflow_rejected_not_null() {
    // Distance across 1e308 scale: diff/squares overflow to inf -> null.
    assert!(handle_op(
        "distance",
        &json!({"point": [1e308, 0], "seeds": [[-1e308, 0]]})
    )
    .is_err());
    // Product coef overflow.
    let big = mv(json!([[[1], 1e308]]));
    assert!(handle_op("product", &json!({"a": big, "b": big})).is_err());
    // Rotate huge vector: wave111 normalized plane direction makes
    // this finite (components ~(-0.29, 1.38)e308); the pre-existing
    // assertion encoded the intermediate-overflow defect.
    let out = handle_op(
        "rotate",
        &json!({"v": [1e308, 1e308], "target": [0, 1], "angle": 1.0}),
    )
    .unwrap();
    assert!(out["rotated"]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x.as_f64().unwrap().is_finite()));
}
#[test]
fn valid_semantics_preserved() {
    // Absent grade defaults to 1; scalar/grade/reverse unchanged.
    let out = handle_op(
        "product",
        &json!({"a": mv(json!([[[], 2.0], [[1], 3.0]])),
                "b": mv(json!([[[2], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["grade_a"]["components"], json!([[[1], 3.0]]));
    assert_eq!(out["scalar_a"], 2.0);
    // Empty components = zero multivector, still valid.
    let z = handle_op(
        "product",
        &json!({"a": mv(json!([])), "b": mv(json!([[[1], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(z["geometric"]["components"], json!([]));
    // -0.0 point partitions as 0.0, no negative zero in output.
    let p = handle_op(
        "partition",
        &json!({"points": [[-0.0, -0.0]], "seeds": [[0, 0]]}),
    )
    .unwrap();
    assert_eq!(p["regions"][0][0].to_string(), "[0.0,0.0]");
}
