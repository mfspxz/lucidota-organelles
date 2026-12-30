//! Wave70: closed schemas, name bound, T2/T3 symmetry, action validation order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_model_pool::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "simulate",
        &json!({"actions":[
        {"action":"load","model":"qwen-0.5b"},
        {"action":"load","model":"reasoning-t2"},
        {"action":"is_loaded","model":"qwen-0.5b"}]}),
    )
    .unwrap();
    assert_eq!(o["used_mb"], json!(3512));
    assert_eq!(o["results"][2]["is_loaded"], json!(true));
    let t = handle_op("tiers", &json!({})).unwrap();
    assert_eq!(t["tiers"].as_array().unwrap().len(), 4);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[1].input_schema["properties"]
        .get("ram_ceiling_mb")
        .is_some());
    assert_eq!(
        m.contracts[1].input_schema["properties"]["actions"]["maxItems"],
        100000
    );
}
#[test]
fn model_name_bounded() {
    let long = "x".repeat(4097);
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"action":"load","model":{"name":long,"ram_mb":10,"tier":"T1"}}]})
    )
    .is_err());
    let long = "x".repeat(100_000);
    let e = handle_op(
        "simulate",
        &json!({"actions":[{"action":"load","model":long}]}),
    )
    .unwrap_err();
    assert!(
        e.message.len() < 200,
        "error echoes unbounded name: {}",
        e.message.len()
    );
}
#[test]
fn t2_t3_exclusion_symmetric() {
    // Loading T2 while T3 resident must fail like the reverse order.
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":20000,"actions":[
        {"action":"load","model":"qwen-7b"},
        {"action":"load","model":"reasoning-t2"}]}),
    )
    .unwrap();
    assert!(o["results"][1].get("error").is_some(), "{o}");
    assert_eq!(o["loaded"].as_array().unwrap().len(), 1);
    assert_eq!(o["loaded"][0]["name"], json!("qwen-7b"));
    // Evicting the T3 to load T2 remains allowed.
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":8000,"actions":[
        {"action":"load","model":"qwen-7b"},
        {"action":"load_with_eviction","model":"reasoning-t2"}]}),
    )
    .unwrap();
    assert_eq!(o["results"][1]["loaded"], json!(true));
    assert_eq!(o["results"][1]["evicted"], json!(["qwen-7b"]));
}
#[test]
fn unknown_action_not_masked_by_model() {
    let e = handle_op(
        "simulate",
        &json!({"actions":[{"action":"bogus","model":123}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("action"), "{}", e.message);
    let e = handle_op(
        "simulate",
        &json!({"actions":[{"action":"x".repeat(5000),"model":"qwen-0.5b"}]}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "error echoes unbounded action");
}
#[test]
fn guard_defaults_preserved() {
    let o = handle_op("simulate", &json!({"actions":[]})).unwrap();
    assert_eq!(o["ram_ceiling_mb"], json!(6000));
    assert_eq!(o["used_mb"], json!(0));
    assert_eq!(o["loaded"], json!([]));
}
