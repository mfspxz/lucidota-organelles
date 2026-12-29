use ref_workshare::handle_op;
use serde_json::json;
#[test]
fn allocate_exact() {
    let o = handle_op(
        "allocate",
        &json!({"total_units":1000,"deterministic_target_pct":90,"groups":["a","b"]}),
    )
    .unwrap();
    assert_eq!(
        o["schema"],
        json!("lucidota.project2501.workshare_allocation.v1")
    );
    assert_eq!(o["total_units"], json!(1000.0));
    assert_eq!(o["deterministic_units"], json!(900.0));
    assert_eq!(o["llm_units"], json!(100.0));
    assert_eq!(
        o["lanes"],
        json!([
        {"group":"a","llm_units":50.0,"llm_share_pct":50.0,"proof_required":true},
        {"group":"b","llm_units":50.0,"llm_share_pct":50.0,"proof_required":true}])
    );
    assert_eq!(o["jzloads"].as_array().unwrap().len(), 4);
    assert_eq!(o["jzloads"][0]["llm_residual_pct"], json!(10.0));
    assert_eq!(o["jzloads"][2]["to"], json!("model_group:a"));
}
#[test]
fn allocate_defaults_and_bounds_exact() {
    let o = handle_op("allocate", &json!({"total_units":100})).unwrap();
    assert_eq!(o["deterministic_target_pct"], json!(90.0));
    assert_eq!(o["lanes"].as_array().unwrap().len(), 4);
    assert_eq!(o["lanes"][0]["llm_units"], json!(2.5));
    assert_eq!(o["lanes"][0]["llm_share_pct"], json!(25.0));
    let o = handle_op(
        "allocate",
        &json!({"total_units":50,"deterministic_target_pct":100,"groups":["a"]}),
    )
    .unwrap();
    assert_eq!(o["deterministic_units"], json!(50.0));
    assert_eq!(o["llm_units"], json!(0.0));
    let o = handle_op(
        "allocate",
        &json!({"total_units":50,"deterministic_target_pct":0,"groups":["a","b","c"]}),
    )
    .unwrap();
    assert_eq!(o["llm_units"], json!(50.0));
    assert_eq!(o["lanes"][0]["llm_share_pct"], json!(33.333333));
}
#[test]
fn allocate_huge_exact() {
    let o = handle_op(
        "allocate",
        &json!({"total_units":1e308,"deterministic_target_pct":100,"groups":["a"]}),
    )
    .unwrap();
    assert_eq!(o["deterministic_units"].as_f64().unwrap(), 1e308);
    assert_eq!(o["llm_units"], json!(0.0));
    assert!(o["total_units"].is_number());
}
#[test]
fn savings_exact() {
    let o = handle_op("savings", &json!({"total_units":1000})).unwrap();
    assert_eq!(o["schema"], json!("lucidota.project2501.token_savings.v1"));
    assert_eq!(o["baseline_llm_units"], json!(1000.0));
    assert_eq!(o["planned_llm_units"], json!(100.0));
    assert_eq!(o["deterministic_units"], json!(900.0));
    assert_eq!(o["token_savings_pct"], json!(90.0));
    assert_eq!(
        o["per_group_llm_units"],
        json!({"codex":25.0,"cohere":25.0,"groq":25.0,"local_models":25.0})
    );
    let o = handle_op(
        "savings",
        &json!({"total_units":1000,"deterministic_target_pct":80,"groups":["a","b"]}),
    )
    .unwrap();
    assert_eq!(o["planned_llm_units"], json!(200.0));
    assert_eq!(o["token_savings_pct"], json!(80.0));
    assert_eq!(o["per_group_llm_units"], json!({"a":100.0,"b":100.0}));
}
#[test]
fn allocate_malformed_rejected() {
    for inp in [
        json!({"total_units":0}),
        json!({"total_units":-1}),
        json!({"total_units":"100"}),
        json!({}),
        json!({"total_units":100,"deterministic_target_pct":-1}),
        json!({"total_units":100,"deterministic_target_pct":101}),
        json!({"total_units":100,"deterministic_target_pct":"90"}),
        json!({"total_units":100,"groups":[]}),
        json!({"total_units":100,"groups":"a"}),
        json!({"total_units":100,"groups":[1]}),
        json!({"total_units":100,"groups":[""]}),
        json!({"total_units":100,"groups":["a","a"]}),
    ] {
        assert!(handle_op("allocate", &inp).is_err(), "{inp}");
    }
}
#[test]
fn savings_malformed_rejected() {
    for inp in [
        json!({"total_units":0}),
        json!({"total_units":"100"}),
        json!({"total_units":100,"groups":["a","a"]}),
        json!({"total_units":100,"groups":"a"}),
        json!({"total_units":100,"groups":[""]}),
    ] {
        assert!(handle_op("savings", &inp).is_err(), "{inp}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
