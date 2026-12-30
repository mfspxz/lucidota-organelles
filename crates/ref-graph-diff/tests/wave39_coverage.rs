use ref_graph_diff::handle_op;
use serde_json::{json, Value};

#[test]
fn diff_multi_partition_order_exact() {
    let old = json!({"b": {"x": ["1"]}, "a": {"y": ["2"], "z": ["3"]}});
    let new = json!({"b": {"x": ["1"], "w": ["4"]}, "a": {"y": ["9"]}});
    let out = handle_op("diff", &json!({"old": old, "new": new})).unwrap();
    assert_eq!(out["added"], json!(["b:w"]));
    assert_eq!(out["removed"], json!(["a:z"]));
    assert_eq!(out["changed"], json!(["a:y"]));
    assert_eq!(out["multiplicity"], json!([]));
    assert_eq!(out["added_count"], json!(1));
    assert_eq!(out["removed_count"], json!(1));
    assert_eq!(out["changed_count"], json!(1));
    assert_eq!(out["multiplicity_count"], json!(0));
}

#[test]
fn diff_unknown_fields_rejected() {
    let g = json!({"p": {"a": ["x"]}});
    assert!(handle_op("diff", &json!({"old": g, "new": g, "detail_capp": 5})).is_err());
    assert!(handle_op("exit_code", &json!({"identical": true, "error_cod": 1})).is_err());
    assert!(handle_op("diff", &json!([])).is_err());
}

#[test]
fn unknown_op_not_found() {
    let e = handle_op("difff", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn diff_padded_names_rejected() {
    // Padded partition/id/hash must not silently form a distinct identity.
    let g = json!({"p": {"a": ["x"]}});
    assert!(handle_op("diff", &json!({"old": {" p": {"a": ["x"]}}, "new": g})).is_err());
    assert!(handle_op("diff", &json!({"old": {"p": {" a": ["x"]}}, "new": g})).is_err());
    assert!(handle_op("diff", &json!({"old": {"p": {"a": [" x"]}}, "new": g})).is_err());
}

#[test]
fn diff_truncation_counts_exact() {
    let mut new = serde_json::Map::new();
    for i in 0..250 {
        new.insert(format!("id{i:03}"), json!(["h"]));
    }
    let out = handle_op(
        "diff",
        &json!({"old": {}, "new": {"p": Value::Object(new)}}),
    )
    .unwrap();
    assert_eq!(out["identical"], json!(false));
    assert_eq!(out["added"].as_array().unwrap().len(), 200);
    assert_eq!(out["added_count"], json!(250));
    assert_eq!(out["removed_count"], json!(0));
}

#[test]
fn diff_input_cap_exact() {
    let attrs: Vec<Value> = (0..100_001).map(|_| json!("h")).collect();
    assert!(handle_op("diff", &json!({"old": {"p": {"a": attrs}}, "new": {}})).is_err());
}
