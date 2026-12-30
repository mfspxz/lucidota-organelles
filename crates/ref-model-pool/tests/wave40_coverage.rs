use ref_model_pool::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("tiers", &json!({"tier":1})).is_err());
    // typo'd ceiling silently fell back to default 6000
    assert!(handle_op("simulate", &json!({"ram_ceiling_mbb":10,"actions":[]})).is_err());
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"action":"load","model":"qwen-0.5b","actoin":"x"}]})
    )
    .is_err());
    assert!(handle_op("simulate", &json!({"actions":[{"action":"load","model":{"name":"x","ram_mb":10,"tier":"T1","ram_mbb":5}}]})).is_err());
    for inp in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("tiers", &inp).is_err(), "{inp}");
        assert!(handle_op("simulate", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn caps_enforced() {
    let actions: Vec<_> = (0..100_001)
        .map(|_| json!({"action":"is_loaded","model":"qwen-0.5b"}))
        .collect();
    assert!(handle_op("simulate", &json!({"actions":actions})).is_err());
}
#[test]
fn blank_or_padded_names_rejected() {
    for model in [
        json!({"name":" ","ram_mb":10,"tier":"T1"}),
        json!({"name":" big","ram_mb":10,"tier":"T1"}),
        json!({"name":"big ","ram_mb":10,"tier":"T1"}),
        json!(" qwen-0.5b"),
        json!("qwen-0.5b "),
    ] {
        assert!(handle_op(
            "simulate",
            &json!({"actions":[{"action":"load","model":model}]})
        )
        .is_err());
    }
    // padded action name must not silently become a different action
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"action":" load","model":"qwen-0.5b"}]})
    )
    .is_err());
}
#[test]
fn padded_name_not_distinct_identity() {
    // "big" and " big" previously occupied two slots
    assert!(handle_op(
        "simulate",
        &json!({"actions":[
        {"action":"load","model":{"name":"big","ram_mb":10,"tier":"T1"}},
        {"action":"load","model":{"name":" big","ram_mb":10,"tier":"T1"}}]})
    )
    .is_err());
}
#[test]
fn defaults_preserved() {
    let o = handle_op("simulate", &json!({"actions":[]})).unwrap();
    assert_eq!(o["ram_ceiling_mb"], json!(6000));
    assert_eq!(o["used_mb"], json!(0));
    assert_eq!(o["loaded"], json!([]));
}
