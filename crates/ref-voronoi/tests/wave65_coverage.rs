//! Wave65: closed schemas, exact-integer bound on coordinates,
//! assign points*seeds work budget.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_voronoi::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "assign",
        &json!({"points":[[0,0],[9,0],[1,0]],"seeds":[[0,0],[10,0]]}),
    )
    .unwrap();
    assert_eq!(o["counts"], json!([2, 1]));
    assert_eq!(o["n_points"], json!(3));
    assert_eq!(o["n_seeds"], json!(2));
}
#[test]
fn schema_closed_all_ops() {
    let want: &[(&str, &[&str])] = &[
        ("distance", &["a", "b"]),
        ("nearest", &["point", "seeds"]),
        ("assign", &["points", "seeds"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn integer_beyond_exact_f64_rejected_not_rounded() {
    // 2^53+1 rounds to 2^53: distinct points looked coincident (d=0).
    assert!(handle_op(
        "distance",
        &json!({"a":[9007199254740993u64,0],"b":[9007199254740992u64,0]})
    )
    .is_err());
    assert!(handle_op("distance", &json!({"a":[-9007199254740993i64,0],"b":[0,0]})).is_err());
    let o = handle_op("distance", &json!({"a":[9007199254740992u64,0],"b":[0,0]})).unwrap();
    assert_eq!(o["distance"].as_f64().unwrap(), 9007199254740992.0);
}
#[test]
fn assign_work_budget_bounded() {
    // Each array is under its 100000 cap, but 4001*4001 nearest-seed
    // scans exceed the 16000000 work budget (ref-lof precedent).
    let pts: Vec<_> = (0..4001).map(|i| json!([i, 0])).collect();
    let e = handle_op("assign", &json!({"points":pts.clone(),"seeds":pts})).unwrap_err();
    assert!(e.message.contains("work budget"), "{}", e.message);
}
#[test]
fn guard_duplicate_seeds_tie_first_and_counts_sum() {
    let o = handle_op(
        "assign",
        &json!({"points":[[0,0],[5,5],[5,5]],"seeds":[[0,0],[0,0]]}),
    )
    .unwrap();
    assert_eq!(o["counts"], json!([3, 0]));
    let sum: u64 = o["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_u64().unwrap())
        .sum();
    assert_eq!(sum, 3);
}
#[test]
fn guard_distance_symmetric_and_negative_zero() {
    let a = handle_op("distance", &json!({"a":[-0.0,0.0],"b":[3,4]})).unwrap();
    let b = handle_op("distance", &json!({"a":[3,4],"b":[0.0,-0.0]})).unwrap();
    assert_eq!(a["distance"].as_f64().unwrap(), 5.0);
    assert_eq!(a["distance"], b["distance"]);
}
