use ref_evolved_hoeffding_gini::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op(
        "bound",
        &json!({"r": 1, "delta": 0.05, "n": 100, "bogus": 1})
    )
    .is_err());
    assert!(
        handle_op(
            "should_split",
            &json!({"best_gain": 0.4, "second_best_gain": 0.1, "r": 1,
                    "delta": 0.05, "n": 100, "tie_thresholdd": 0.5})
        )
        .is_err(),
        "typo tie_threshold silently defaulted"
    );
    assert!(
        handle_op(
            "hybrid",
            &json!({"parent": [5, 5], "splits": {}, "deltaa": 0.5})
        )
        .is_err(),
        "typo delta silently defaulted"
    );
    assert!(
        handle_op("gini_coefficient", &json!([1, 2])).is_err(),
        "non-object"
    );
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("boundd", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn hybrid_optionals_validated_even_without_candidates() {
    // Empty splits early-returned before validating delta/tie/n_samples.
    for extra in [
        json!({"delta": "x"}),
        json!({"delta": 2}),
        json!({"tie_threshold": 2}),
        json!({"n_samples": 0}),
        json!({"n_samples": "x"}),
    ] {
        let mut inp = json!({"parent": [5, 5], "splits": {}});
        inp.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(handle_op("hybrid", &inp).is_err(), "{extra} ignored");
    }
    // Valid empty-splits semantics preserved.
    let out = handle_op("hybrid", &json!({"parent": [5, 5], "splits": {}})).unwrap();
    assert_eq!(out["reason"], "no_candidates");
}
#[test]
fn padded_split_attribute_rejected() {
    // " a" and "a" are the same attribute identity; padded key accepted.
    assert!(handle_op(
        "gains",
        &json!({"parent": [5, 5],
                "splits": {" a": [[5, 0], [0, 5]], "a": [[5, 0], [0, 5]]}})
    )
    .is_err());
    assert!(handle_op(
        "gains",
        &json!({"parent": [5, 5], "splits": {"a ": [[5, 0], [0, 5]]}})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let values: Vec<f64> = (0..100_001).map(|i| i as f64).collect();
    assert!(handle_op("gini_coefficient", &json!({"values": values})).is_err());
    let counts = vec![1.0; 100_001];
    assert!(handle_op("impurity", &json!({"counts": counts})).is_err());
    // gains work splits*parent > 10M: 3000 splits x 4000 classes.
    let parent = vec![2.0; 4_000];
    let half = vec![1.0; 4_000];
    let mut splits = serde_json::Map::new();
    for i in 0..3_000 {
        splits.insert(format!("a{i}"), json!([half, half]));
    }
    assert!(handle_op("gains", &json!({"parent": parent, "splits": splits})).is_err());
}
#[test]
fn neg_zero_and_valid_semantics_preserved() {
    // Gain of a useless split is +0.0, never -0.0.
    let out = handle_op(
        "gain",
        &json!({"parent": [5, 5], "left": [5, 5], "right": [0, 0]}),
    )
    .unwrap();
    assert_eq!(out["gain"].to_string(), "0.0");
    // -0.0 counts/values behave as 0.
    let out = handle_op("gini_coefficient", &json!({"values": [-0.0, -0.0]})).unwrap();
    assert_eq!(out["gini"].to_string(), "0.0");
    // Absent optionals keep defaults.
    let out = handle_op(
        "score",
        &json!({"parent": [5, 5], "left": [5, 0], "right": [0, 5]}),
    )
    .unwrap();
    assert!((out["gain"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    assert!(out["epsilon"].as_f64().unwrap() > 0.0);
}
