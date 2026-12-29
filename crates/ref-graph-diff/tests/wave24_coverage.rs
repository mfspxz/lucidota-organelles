use ref_graph_diff::handle_op;
use serde_json::json;

#[test]
fn diff_exact_classes() {
    let old = json!({"p": {"keep": ["a"], "gone": ["x"], "chg": ["a"], "mult": ["a", "a"]}});
    let new = json!({"p": {"keep": ["a"], "chg": ["b"], "mult": ["a"], "fresh": ["y"]}});
    let out = handle_op("diff", &json!({"old": old, "new": new})).unwrap();
    assert_eq!(out["identical"], json!(false));
    assert_eq!(out["exit_code"], json!(2));
    assert_eq!(out["added"], json!(["p:fresh"]));
    assert_eq!(out["removed"], json!(["p:gone"]));
    assert_eq!(out["changed"], json!(["p:chg"]));
    assert_eq!(out["multiplicity"], json!(["p:mult"]));
    assert_eq!(out["detail_cap"], json!(200));
}

#[test]
fn diff_identical_and_exit_code_exact() {
    let g = json!({"p": {"a": ["x", "y"]}});
    let out = handle_op("diff", &json!({"old": g, "new": g})).unwrap();
    assert_eq!(out["identical"], json!(true));
    assert_eq!(out["exit_code"], json!(0));
    assert_eq!(
        handle_op("exit_code", &json!({"identical": true})).unwrap()["exit_code"],
        json!(0)
    );
    assert_eq!(
        handle_op("exit_code", &json!({"identical": false})).unwrap()["exit_code"],
        json!(2)
    );
    let out = handle_op("diff", &json!({"old": {}, "new": {}})).unwrap();
    assert_eq!(out["identical"], json!(true));
}

#[test]
fn diff_reject_mistyped_partition() {
    // Non-object partition must not launder to empty (vacuous identical / all-added).
    assert!(handle_op("diff", &json!({"old": {"p": 42}, "new": {"p": 43}})).is_err());
    assert!(handle_op(
        "diff",
        &json!({"old": {"p": 42}, "new": {"p": {"a": ["x"]}}})
    )
    .is_err());
    assert!(handle_op(
        "diff",
        &json!({"old": {"p": ["a"]}, "new": {"p": {"a": ["x"]}}})
    )
    .is_err());
    assert!(handle_op("diff", &json!({"old": [], "new": {}})).is_err());
}

#[test]
fn diff_reject_mistyped_attrs() {
    // Non-string attrs must not be filter_map-dropped into identical.
    let old = json!({"p": {"a": ["x", 42]}});
    let new = json!({"p": {"a": ["x"]}});
    assert!(handle_op("diff", &json!({"old": old, "new": new})).is_err());
    let old = json!({"p": {"a": "x"}});
    let new = json!({"p": {"a": ["x"]}});
    assert!(handle_op("diff", &json!({"old": old, "new": new})).is_err());
    let old = json!({"p": {"a": [1]}});
    let new = json!({"p": {"a": ["1"]}});
    assert!(handle_op("diff", &json!({"old": old, "new": new})).is_err());
}

#[test]
fn exit_code_reject_mistyped() {
    for bad in [
        json!({"identical": "true"}),
        json!({"identical": 1}),
        json!({}),
    ] {
        assert!(handle_op("exit_code", &bad).is_err(), "{bad}");
    }
}

#[test]
fn diff_detail_cap_and_blank_keys() {
    let mut new = serde_json::Map::new();
    for i in 0..250 {
        new.insert(format!("id{i:03}"), json!(["x"]));
    }
    let out = handle_op("diff", &json!({"old": {}, "new": {"p": new}})).unwrap();
    assert_eq!(out["identical"], json!(false));
    assert_eq!(
        out["added"].as_array().unwrap().len(),
        200,
        "detail_cap honoured"
    );
    assert!(
        handle_op("diff", &json!({"old": {"": {"a": ["x"]}}, "new": {}})).is_err(),
        "blank partition"
    );
    assert!(
        handle_op("diff", &json!({"old": {"p": {"": ["x"]}}, "new": {}})).is_err(),
        "blank id"
    );
    assert!(
        handle_op("diff", &json!({"old": {"p": {"a": [""]}}, "new": {}})).is_err(),
        "blank attr hash"
    );
}
