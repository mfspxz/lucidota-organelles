use ref_voronoi::handle_op;
use serde_json::json;
#[test]
fn exact_valid_preserved() {
    let out = handle_op("distance", &json!({"a": [0, 0], "b": [3, 4]})).unwrap();
    assert_eq!(out["distance"], json!(5.0));
    let out = handle_op(
        "assign",
        &json!({"seeds": [[0, 0], [10, 0]], "points": [[1, 1], [9, -1], [5, 0]]}),
    )
    .unwrap();
    assert_eq!(out["counts"], json!([2, 1]));
}
#[test]
fn unknown_field_rejected() {
    for (op, bad) in [
        (
            "distance",
            json!({"a": [0, 0], "b": [1, 1], "seeds": [[0, 0]]}),
        ),
        (
            "nearest",
            json!({"point": [0, 0], "seeds": [[0, 0]], "points": []}),
        ),
        (
            "assign",
            json!({"seeds": [[0, 0]], "points": [], "point": [0, 0]}),
        ),
        ("nearest", json!([[0, 0]])),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn overflow_seed_not_fatal_when_exact_seed_exists() {
    // The first seed's distance overflowed and aborted the whole query,
    // even though the second seed is the point itself.
    let out = handle_op(
        "nearest",
        &json!({"point": [-1e308, 0], "seeds": [[1e308, 0], [-1e308, 0]]}),
    )
    .unwrap();
    assert_eq!(out["seed_index"], json!(1));
    assert_eq!(out["distance"], json!(0.0));
    let out = handle_op(
        "assign",
        &json!({"seeds": [[1e308, 0], [-1e308, 0]],
                "points": [[-1e308, 0], [1e308, 0]]}),
    )
    .unwrap();
    assert_eq!(out["counts"], json!([1, 1]));
}
#[test]
fn all_overflow_still_rejected() {
    assert!(handle_op(
        "nearest",
        &json!({"point": [-1e308, 0], "seeds": [[1e308, 0]]})
    )
    .is_err());
    assert!(handle_op(
        "assign",
        &json!({"seeds": [[1e308, 0]], "points": [[-1e308, 0]]})
    )
    .is_err());
    assert!(handle_op("distance", &json!({"a": [-1e308, 0], "b": [1e308, 0]})).is_err());
}
#[test]
fn seeds_and_points_bounded() {
    let seeds = vec![json!([0, 0]); 100_001];
    assert!(handle_op("nearest", &json!({"point": [0, 0], "seeds": seeds})).is_err());
    let points = vec![json!([0, 0]); 100_001];
    assert!(handle_op("assign", &json!({"seeds": [[0, 0]], "points": points})).is_err());
}
#[test]
fn tie_empty_and_unknown_preserved() {
    let out = handle_op(
        "nearest",
        &json!({"point": [1, 1], "seeds": [[0, 0], [2, 2]]}),
    )
    .unwrap();
    assert_eq!(out["seed_index"], json!(0));
    let out = handle_op("assign", &json!({"seeds": [], "points": []})).unwrap();
    assert_eq!(out["counts"], json!([]));
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
}
