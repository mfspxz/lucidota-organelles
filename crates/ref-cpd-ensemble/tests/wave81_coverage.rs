use ref_cpd_ensemble::{
    ensemble_vote, handle_op, manifest, segments, DetectorVotes, EnsembleConfig,
};
use serde_json::json;
#[test]
fn valid_semantics_preserved81() {
    let v = handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": [10]}, {"detector": "b", "points": [12]}],
                "series": vec![1.0; 20]}),
    )
    .unwrap();
    assert_eq!(v["confirmed"], json!([12]));
    assert_eq!(v["segments"][0]["total"], 12.0);
    // Genuine segment-total overflow still rejected.
    assert!(handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": [2]}, {"detector": "b", "points": [2]}],
                "series": [1e308, 1e308, 1.0]})
    )
    .is_err());
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        for k in ["detectors", "tolerance", "min_votes", "series"] {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let mut i = json!({"detectors": [{"detector": "a", "points": []}]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("vote", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first81() {
    let e = handle_op("vote", &json!({"detectors": "oops", "tolerance": "7"})).unwrap_err();
    assert!(e.message.contains("tolerance"), "{}", e.message);
    let e = handle_op("vote", &json!({"detectors": "oops", "min_votes": 0})).unwrap_err();
    assert!(e.message.contains("min_votes"), "{}", e.message);
    let e = handle_op("vote", &json!({"detectors": "oops", "series": [1.0, "x"]})).unwrap_err();
    assert!(e.message.contains("series"), "{}", e.message);
}
#[test]
fn identity_and_points_shape_budgets81() {
    assert!(handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a".repeat(4097), "points": []}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a\u{1}b", "points": []}]})
    )
    .is_err());
    let many: Vec<_> = (0..300)
        .map(|i| json!({"detector": format!("{i:04}{}", "a".repeat(3996)), "points": []}))
        .collect();
    assert!(handle_op("vote", &json!({"detectors": many})).is_err());
    // Points cap was checked only after converting every point: a
    // mistyped entry past the cap masked the cap error.
    let mut pts: Vec<_> = (0..100_001).map(|i| json!(i % 1000)).collect();
    pts[100_000] = json!("x");
    let e = handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": pts}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("capped"), "{}", e.message);
}
#[test]
fn overflow_fallback_and_direct_api81() {
    // Partial sums overflow although the segment total/mean are finite.
    let v = handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": []}],
                "series": [1.7e308, 1.7e308, -1.7e308, -1.7e308]}),
    )
    .unwrap();
    assert_eq!(v["segments"][0]["total"], 0.0);
    assert_eq!(v["segments"][0]["mean"], 0.0);
    let segs = segments(&[1.7e308, 1.7e308, -1.7e308, -1.7e308], &[]);
    assert_eq!(segs[0].total, 0.0);
    // Integer series beyond 2^53 rounded silently.
    assert!(handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": []}],
                "series": [9007199254740993u64]})
    )
    .is_err());
    // Direct API: one detector under a duplicate name counted twice.
    let dets = vec![
        DetectorVotes {
            detector: "a".into(),
            points: vec![10],
        },
        DetectorVotes {
            detector: "a".into(),
            points: vec![11],
        },
    ];
    let b = ensemble_vote(&dets, &EnsembleConfig::default());
    assert_eq!(b[0].votes, 1);
    assert!(!b[0].confirmed);
}
#[test]
fn guard_defaults_and_empty81() {
    let v = handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": []}]}),
    )
    .unwrap();
    assert_eq!(v["confirmed"], json!([]));
    assert!(v.get("segments").is_none());
    let v = handle_op(
        "vote",
        &json!({"detectors": [{"detector": "a", "points": [1]}], "min_votes": 99}),
    )
    .unwrap();
    assert_eq!(v["boundaries"][0]["confirmed"], false);
}
