use ref_episodes::handle_op;
use serde_json::json;
fn base() -> serde_json::Value {
    json!({"events":[[0,0],[1,1]],"type_names":["A","B"],
           "window_days":1,"min_support":1,"max_len":2})
}
#[test]
fn unknown_fields_and_typos_rejected() {
    let mut v = base();
    v["bogus"] = json!(1);
    assert!(handle_op("mine", &v).is_err());
    // Typo'd window_days silently fell back to default 7.
    let mut v = base();
    v.as_object_mut().unwrap().remove("window_days");
    v["window_dayss"] = json!(1);
    assert!(handle_op("mine", &v).is_err());
    assert!(handle_op("mine", &json!([0])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_padded_type_names() {
    assert_eq!(handle_op("min", &json!({})).unwrap_err().code, "not_found");
    // Padded names are distinct identities from their trimmed form.
    let mut v = base();
    v["type_names"] = json!([" A", "A"]);
    assert!(handle_op("mine", &v).is_err());
    let mut v = base();
    v["type_names"] = json!(["A ", "B"]);
    assert!(handle_op("mine", &v).is_err());
}
#[test]
fn unbounded_events_and_names_capped() {
    let events: Vec<_> = (0..100_001).map(|_| json!([0, 0])).collect();
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":["A"],
                "window_days":1,"min_support":1,"max_len":1})
    )
    .is_err());
    let long = "x".repeat(1_000_001);
    assert!(handle_op(
        "mine",
        &json!({"events":[[0,0]],"type_names":[long],
                "window_days":1,"min_support":1,"max_len":1})
    )
    .is_err());
}
#[test]
fn window_work_capped() {
    // 3000 events spread over ~3660 days, window 3660: each event is
    // pushed into ~3660 windows (~11M pushes + support scans).
    let events: Vec<_> = (0..3000)
        .map(|i| json!([i64::from(i) * 86_400 * 3660 / 3000, 0]))
        .collect();
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":["A"],
                "window_days":3660,"min_support":1,"max_len":1})
    )
    .is_err());
}
#[test]
fn candidate_blowup_capped() {
    // 32 types each once in one window, max_len 5: every increasing
    // subsequence is frequent (~240k episodes emitted).
    let names: Vec<String> = (0..32).map(|i| format!("T{i}")).collect();
    let events: Vec<_> = (0..32).map(|i| json!([i, i])).collect();
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":names,
                "window_days":1,"min_support":1,"max_len":5})
    )
    .is_err());
}
#[test]
fn valid_semantics_and_defaults_preserved() {
    // Empty events: preserved vacuous result (pre-existing semantics).
    let out = handle_op("mine", &json!({"events":[],"type_names":["A","B"]})).unwrap();
    assert_eq!(out["episodes"], json!([]));
    assert_eq!(out["total_windows"], json!(0));
    // Absent config defaults preserved; duplicate events preserved.
    let out = handle_op("mine", &base()).unwrap();
    assert_eq!(out["n_events"], json!(2));
    assert_eq!(out["episodes"].as_array().unwrap().len(), 3);
}
