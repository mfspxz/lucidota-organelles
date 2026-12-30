use ref_cpd_ensemble::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[2]},{"detector":"b","points":[2]}],
        "series":[1,2]}),
    )
    .unwrap();
    assert_eq!(r["confirmed"], json!([2]));
    assert_eq!(r["segments"].as_array().unwrap().len(), 1);
    let r = handle_op("vote", &json!({"detectors":[{"detector":"a","points":[]}]})).unwrap();
    assert_eq!(r["boundaries"], json!([]));
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[1]}],"tolerances":7})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[1],"bogus":1}]})
    )
    .is_err());
    assert!(handle_op("vote", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn detector_identity_and_duplicate_points() {
    // Padded name counted as a second distinct detector: self-confirmation.
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[10]},
        {"detector":" a","points":[11]}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a ","points":[10]}]})
    )
    .is_err());
    // Duplicate point from one detector skews members/median.
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[10,10,20]}]})
    )
    .is_err());
}
#[test]
fn vacuous_and_absurd_config_rejected() {
    assert!(
        handle_op("vote", &json!({"detectors":[]})).is_err(),
        "vacuous vote"
    );
    // min_votes beyond detector count is preserved valid semantics
    // (wave21 solo-detector vote with default min_votes=2).
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[1]}],"min_votes":2})
    )
    .is_ok());
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[1]}],"tolerance":1_000_001})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[1_000_001]}]})
    )
    .is_err());
    assert!(
        handle_op(
            "vote",
            &json!({"detectors":[{"detector":"a","points":[0]}],"min_votes":1,"series":[]})
        )
        .is_err(),
        "empty series"
    );
}
#[test]
fn unbounded_inputs_capped() {
    let dets: Vec<_> = (0..100_001)
        .map(|i| json!({"detector":format!("d{i}"),"points":[]}))
        .collect();
    assert!(handle_op("vote", &json!({"detectors":dets,"min_votes":1})).is_err());
    let points: Vec<_> = (0..100_001).collect();
    assert!(handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":points}],"min_votes":1})
    )
    .is_err());
}
#[test]
fn negative_zero_segment_normalized() {
    let r = handle_op(
        "vote",
        &json!({"detectors":[{"detector":"a","points":[0]}],"min_votes":1,
        "series":[-0.0,-0.0]}),
    )
    .unwrap();
    for k in ["total", "mean"] {
        let v = r["segments"][0][k].as_f64().unwrap();
        assert_eq!(v, 0.0);
        assert!(v.is_sign_positive(), "{k} -0.0");
    }
}
