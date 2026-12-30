//! Wave65: closed schemas (eps declared), exact-integer bound,
//! optional eps parsed before required fields.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_fisher::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("beam", &json!({"theta":0,"center":0,"width":2})).unwrap();
    assert_eq!(o["intensity"].as_f64().unwrap(), 1.0);
    let o = handle_op(
        "best_angle",
        &json!({"candidates":[2,1.5,-2],"center":0,"width":1}),
    )
    .unwrap();
    assert_eq!(o["theta"].as_f64().unwrap(), 1.5);
}
#[test]
fn schema_closed_optional_declared() {
    let want: &[(&str, &[&str])] = &[
        ("beam", &["theta", "center", "width"]),
        ("score", &["theta", "center", "width", "eps"]),
        ("best_angle", &["candidates", "center", "width"]),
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
    assert!(handle_op(
        "beam",
        &json!({"theta":9007199254740993u64,"center":9007199254740992u64,"width":1})
    )
    .is_err());
    assert!(handle_op(
        "best_angle",
        &json!({"candidates":[9007199254740993u64],"center":0,"width":1})
    )
    .is_err());
    let o = handle_op(
        "beam",
        &json!({"theta":9007199254740992u64,"center":9007199254740992u64,"width":1}),
    )
    .unwrap();
    assert_eq!(o["intensity"].as_f64().unwrap(), 1.0);
}
#[test]
fn mistyped_optional_eps_not_masked_by_required() {
    let e = handle_op(
        "score",
        &json!({"theta":"x","center":0,"width":1,"eps":"y"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eps"), "{}", e.message);
}
#[test]
fn guard_beam_decays_monotonically_from_center() {
    let vals: Vec<f64> = [0.0, 1.0, 2.0, 3.0]
        .iter()
        .map(|t| {
            handle_op("beam", &json!({"theta":t,"center":0,"width":1})).unwrap()["intensity"]
                .as_f64()
                .unwrap()
        })
        .collect();
    assert!(vals.windows(2).all(|w| w[0] > w[1] && w[1] > 0.0));
}
#[test]
fn guard_score_nonnegative_and_zero_at_center() {
    for t in [-3.0, -1.0, 0.0, 1.0, 3.0] {
        let o = handle_op("score", &json!({"theta":t,"center":0,"width":1})).unwrap();
        assert!(o["score"].as_f64().unwrap() >= 0.0);
    }
    let o = handle_op("score", &json!({"theta":0,"center":0,"width":1})).unwrap();
    assert_eq!(o["score"].as_f64().unwrap(), 0.0);
}
