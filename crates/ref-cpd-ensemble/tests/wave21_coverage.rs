use ref_cpd_ensemble::handle_op;
use serde_json::json;

#[test]
fn vote_exact() {
    let out = handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": [10]},
        {"detector": "b", "points": [12]},
        {"detector": "c", "points": [50]}]}),
    )
    .unwrap();
    assert_eq!(out["confirmed"], json!([12])); // upper median of [10,12]
    assert_eq!(out["boundaries"][0]["votes"], json!(2));
    assert_eq!(out["boundaries"][0]["confirmed"], json!(true));
    assert_eq!(out["boundaries"][1]["confirmed"], json!(false));
    // One detector voting twice in a cluster still counts once.
    let solo = handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": [10, 11]}]}),
    )
    .unwrap();
    assert_eq!(solo["confirmed"], json!([]));
    assert_eq!(solo["boundaries"][0]["votes"], json!(1));
}

#[test]
fn diameter_bounded_no_chaining() {
    // 0,7,14 with tolerance 7: single-linkage would chain all three;
    // diameter-bounded clustering splits [0,7] and [14].
    let out = handle_op(
        "vote",
        &json!({"tolerance": 7, "min_votes": 2, "detectors": [
        {"detector": "a", "points": [0, 14]},
        {"detector": "b", "points": [7]}]}),
    )
    .unwrap();
    assert_eq!(out["boundaries"].as_array().unwrap().len(), 2);
    assert_eq!(out["boundaries"][0]["members"], json!([0, 7]));
    assert_eq!(out["confirmed"], json!([7]));
}

#[test]
fn segments_exact() {
    let out = handle_op(
        "vote",
        &json!({
        "detectors": [{"detector": "a", "points": [2]}, {"detector": "b", "points": [2]}],
        "series": [1, 2, 3, 4]}),
    )
    .unwrap();
    assert_eq!(out["confirmed"], json!([2]));
    assert_eq!(out["segments"][0]["start"], json!(0));
    assert_eq!(out["segments"][0]["end"], json!(2));
    assert_eq!(out["segments"][0]["mean"], json!(1.5));
    assert_eq!(out["segments"][0]["total"], json!(3.0));
    assert_eq!(out["segments"][1]["mean"], json!(3.5));
    assert_eq!(out["segments"][1]["length"], json!(2));
}

#[test]
fn detector_mistypes_rejected_not_dropped() {
    // Mistyped points were filter_map-dropped; mistyped points field
    // became empty; mistyped name became "?"; the same detector listed
    // twice counted as two distinct voters and could self-confirm.
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": [10, -1]}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": [10, 10.5]}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": "10"}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"points": [10]}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "", "points": [10]}]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({"detectors": [
        {"detector": "a", "points": [10]},
        {"detector": "a", "points": [11]}]})
    )
    .is_err());
    assert!(handle_op("vote", &json!({"detectors": ["a"]})).is_err());
}

#[test]
fn config_mistypes_rejected_not_defaulted() {
    let dets = json!([{"detector": "a", "points": [10]}]);
    assert!(handle_op("vote", &json!({"detectors": dets, "tolerance": "7"})).is_err());
    assert!(handle_op("vote", &json!({"detectors": dets, "tolerance": -1})).is_err());
    assert!(handle_op("vote", &json!({"detectors": dets, "min_votes": "2"})).is_err());
    // min_votes 0 confirmed every cluster, including singletons.
    assert!(handle_op("vote", &json!({"detectors": dets, "min_votes": 0})).is_err());
    assert!(handle_op("vote", &json!({"detectors": dets, "min_votes": -1})).is_err());
}

#[test]
fn series_overflow_and_out_of_range_rejected() {
    // Segment total 1e308+1e308 overflowed to JSON null.
    assert!(handle_op(
        "vote",
        &json!({
        "detectors": [{"detector": "a", "points": [2]}, {"detector": "b", "points": [2]}],
        "series": [1e308, 1e308, 1.0]})
    )
    .is_err());
    // Confirmed point beyond the series was silently clamped in segments
    // while `confirmed` still reported the out-of-range index.
    assert!(handle_op(
        "vote",
        &json!({
        "detectors": [{"detector": "a", "points": [99]}, {"detector": "b", "points": [99]}],
        "series": [1, 2, 3]})
    )
    .is_err());
    assert!(handle_op(
        "vote",
        &json!({
        "detectors": [{"detector": "a", "points": [1]}, {"detector": "b", "points": [1]}],
        "series": [1, "x", 3]})
    )
    .is_err());
}
