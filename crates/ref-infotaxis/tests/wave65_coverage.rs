//! Wave65: closed schemas (eps declared), exact-integer bound on
//! masses, optional eps parsed before probability conversion.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_infotaxis::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("entropy", &json!({"probabilities":[1,1]})).unwrap();
    assert!((o["entropy"].as_f64().unwrap() - std::f64::consts::LN_2).abs() < 1e-12);
    let o = handle_op(
        "expected",
        &json!({"p_hit":1,"hit_state":[1,1],"miss_state":[1,0]}),
    )
    .unwrap();
    assert!((o["expected_entropy"].as_f64().unwrap() - std::f64::consts::LN_2).abs() < 1e-12);
}
#[test]
fn schema_closed_optional_declared() {
    let want: &[(&str, &[&str])] = &[
        ("entropy", &["probabilities", "eps"]),
        ("expected", &["p_hit", "hit_state", "miss_state"]),
        ("best_action", &["actions"]),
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
        "entropy",
        &json!({"probabilities":[9007199254740993u64,9007199254740992u64]})
    )
    .is_err());
    let o = handle_op(
        "entropy",
        &json!({"probabilities":[9007199254740992u64,9007199254740992u64]}),
    )
    .unwrap();
    assert!((o["entropy"].as_f64().unwrap() - std::f64::consts::LN_2).abs() < 1e-12);
}
#[test]
fn mistyped_optional_eps_not_masked_by_probabilities() {
    let e = handle_op("entropy", &json!({"probabilities":[null],"eps":"x"})).unwrap_err();
    assert!(e.message.contains("eps"), "{}", e.message);
}
#[test]
fn guard_permutation_and_mass_scaling_invariance() {
    let a = handle_op("entropy", &json!({"probabilities":[1,2,3]})).unwrap();
    let b = handle_op("entropy", &json!({"probabilities":[3,1,2]})).unwrap();
    let c = handle_op("entropy", &json!({"probabilities":[1000,2000,3000]})).unwrap();
    let (a, b, c) = (
        a["entropy"].as_f64().unwrap(),
        b["entropy"].as_f64().unwrap(),
        c["entropy"].as_f64().unwrap(),
    );
    assert!((a - b).abs() < 1e-12 && (a - c).abs() < 1e-12);
    assert!(a >= 0.0 && a <= 3.0f64.ln() + 1e-12);
}
#[test]
fn guard_best_action_tie_by_name() {
    let o = handle_op(
        "best_action",
        &json!({"actions":{"b":[0.5,[1,1],[1,1]],"a":[0.5,[1,1],[1,1]]}}),
    )
    .unwrap();
    assert_eq!(o["action"], json!("a"));
}
