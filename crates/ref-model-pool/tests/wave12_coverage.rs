use ref_model_pool::handle_op;
use serde_json::json;
#[test]
fn tiers_exact() {
    let o = handle_op("tiers", &json!({})).unwrap();
    assert_eq!(
        o["tiers"],
        json!([
            {"name":"qwen-0.5b","ram_mb":512,"tier":"T1"},
            {"name":"reasoning-t2","ram_mb":3000,"tier":"T2"},
            {"name":"tool-t2","ram_mb":2600,"tier":"T2"},
            {"name":"qwen-7b","ram_mb":7000,"tier":"T3"}
        ])
    );
}
#[test]
fn simulate_load_and_exclusion_exact() {
    let o = handle_op(
        "simulate",
        &json!({"actions":[
            {"action":"load","model":"qwen-0.5b"},
            {"action":"load","model":"reasoning-t2"},
            {"action":"is_loaded","model":"tool-t2"},
            {"action":"load","model":"qwen-7b"}
        ]}),
    )
    .unwrap();
    assert_eq!(o["ram_ceiling_mb"], json!(6000));
    assert_eq!(o["used_mb"], json!(3512));
    assert_eq!(o["results"][2]["is_loaded"], json!(false));
    assert_eq!(
        o["results"][3]["error"],
        json!("T3 mutually exclusive with T2 resident")
    );
    assert_eq!(o["loaded"].as_array().unwrap().len(), 2);
}
#[test]
fn simulate_eviction_exact() {
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":6000,"actions":[
            {"action":"load","model":"reasoning-t2"},
            {"action":"load","model":"tool-t2"},
            {"action":"load_with_eviction","model":{"name":"big","ram_mb":1000,"tier":"T1"}}
        ]}),
    )
    .unwrap();
    assert_eq!(o["results"][2]["evicted"], json!(["reasoning-t2"]));
    assert_eq!(o["results"][2]["loaded"], json!(true));
    assert_eq!(o["used_mb"], json!(3600));
    assert_eq!(o["loaded"][0]["name"], json!("tool-t2"));
    assert_eq!(o["loaded"][1]["name"], json!("big"));
}
#[test]
fn reload_and_failed_eviction_are_atomic() {
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":6000,"actions":[
            {"action":"load","model":"reasoning-t2"},
            {"action":"load","model":"tool-t2"},
            {"action":"load","model":"reasoning-t2"},
            {"action":"load_with_eviction","model":"qwen-7b"}
        ]}),
    )
    .unwrap();
    assert_eq!(o["results"][2]["loaded"], json!(true));
    assert_eq!(o["results"][3]["error"], json!("RAM ceiling exceeded"));
    assert_eq!(o["results"][3]["evicted"], json!([]));
    assert_eq!(o["used_mb"], json!(5600));
    assert_eq!(o["loaded"].as_array().unwrap().len(), 2);
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":10000,"actions":[
            {"action":"load","model":"reasoning-t2"},
            {"action":"load_with_eviction","model":"qwen-7b"}
        ]}),
    )
    .unwrap();
    assert_eq!(o["results"][1]["evicted"], json!([]));
    assert_eq!(o["used_mb"], json!(3000));
}
#[test]
fn ceiling_and_action_malformed_rejected() {
    for ceiling in [json!("6000"), json!(6000.5), json!(true), json!(-1)] {
        assert!(
            handle_op(
                "simulate",
                &json!({"ram_ceiling_mb":ceiling,"actions":[]})
            )
            .is_err(),
            "ceiling={ceiling}"
        );
    }
    assert!(handle_op("simulate", &json!({})).is_err());
    assert!(handle_op("simulate", &json!({"actions":{}})).is_err());
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"model":"qwen-0.5b"}]})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"action":"unload","model":"qwen-0.5b"}]})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"actions":["load"]})
    )
    .is_err());
    assert!(handle_op(
        "simulate",
        &json!({"actions":[{"action":"load"}]})
    )
    .is_err());
}
#[test]
fn tier_malformed_rejected() {
    for model in [
        json!({"name":"x","ram_mb":0,"tier":"T1"}),
        json!({"name":"x","ram_mb":-5,"tier":"T1"}),
        json!({"name":"x","ram_mb":1.5,"tier":"T1"}),
        json!({"name":"x","ram_mb":"512","tier":"T1"}),
        json!({"name":"x","ram_mb":2000000000i64,"tier":"T1"}),
        json!({"name":"x","ram_mb":512,"tier":"T9"}),
        json!({"name":"x","ram_mb":512,"tier":""}),
        json!({"name":"","ram_mb":512,"tier":"T1"}),
        json!({"ram_mb":512,"tier":"T1"}),
        json!("unknown-model"),
    ] {
        assert!(
            handle_op(
                "simulate",
                &json!({"actions":[{"action":"load","model":model}]})
            )
            .is_err(),
            "model={model}"
        );
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
