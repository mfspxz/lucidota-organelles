use ref_infotaxis::{entropy, handle_op};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn unknown_stray_nonobject_rejected() {
    assert!(handle_op("entropy", &json!({"probabilities":[0.5,0.5],"p_hit":0.5})).is_err());
    assert!(handle_op(
        "expected",
        &json!({"p_hit":0.5,"hit_state":[1],"miss_state":[1],"eps":0.5})
    )
    .is_err());
    assert!(handle_op(
        "best_action",
        &json!({"actions":{"a":[0,[1],[1]]},"probabilities":[1]})
    )
    .is_err());
    assert!(handle_op("entropy", &json!([0.5, 0.5])).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("bogus", &json!({"probabilities":"x"}))
            .unwrap_err()
            .code,
        "not_found"
    );
}
#[test]
fn unbounded_rejected() {
    assert!(handle_op("entropy", &json!({"probabilities":vec![1.0;1_000_001]})).is_err());
    let mut actions = serde_json::Map::new();
    for i in 0..100_001 {
        actions.insert(format!("a{i}"), json!([0, [1], [1]]));
    }
    assert!(handle_op("best_action", &json!({"actions":actions})).is_err());
}
#[test]
fn exact_uniform_and_eps_floor() {
    approx(
        handle_op("entropy", &json!({"probabilities":[1,1,1,1]})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        1.3862943611198906,
    );
    approx(
        handle_op("entropy", &json!({"probabilities":[0.5,0.5],"eps":0.9})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        0.10536051565782628,
    );
    approx(
        handle_op("entropy", &json!({"probabilities":[1,-0.0]})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        0.0,
    );
}
#[test]
fn tiny_mass_and_expected_edges() {
    let v = handle_op("entropy", &json!({"probabilities":[1,1e-308]})).unwrap()["entropy"]
        .as_f64()
        .unwrap();
    assert!((0.0..1e-300).contains(&v), "{v}");
    approx(
        handle_op(
            "expected",
            &json!({"p_hit":0.25,"hit_state":[1,1],"miss_state":[1,1,1,1]}),
        )
        .unwrap()["expected_entropy"]
            .as_f64()
            .unwrap(),
        0.25 * std::f64::consts::LN_2 + 0.75 * 1.3862943611198906,
    );
}
#[test]
fn direct_entropy_malformed() {
    assert!(entropy(&[f64::NAN, 1.0], 1e-12).is_err());
    assert!(entropy(&[0.5, 0.5], f64::NAN).is_err());
    assert!(entropy(&[], 1e-12).is_err());
    assert!(entropy(&[f64::INFINITY], 1e-12).is_err());
}
