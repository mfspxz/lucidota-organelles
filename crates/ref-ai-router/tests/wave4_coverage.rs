// Wave4 thin-coverage: ref-ai-router had 1 manifest test / 402 src LOC.
use ref_ai_router::handle_op;
use serde_json::json;

#[test]
fn select_nvidia_small_prompt_uses_bolt() {
    let r = handle_op(
        "select_nvidia",
        &json!({"messages":[
        {"content":"hi"}],"max_tokens":128}),
    )
    .unwrap();
    assert_eq!(r["model"], "nvidia/nemotron-3.5-bolt-e4b");
    assert_eq!(r["vision"], false);
}
#[test]
fn select_nvidia_vision_and_large() {
    let r = handle_op(
        "select_nvidia",
        &json!({"messages":[
        {"content":[{"type":"image_url","image_url":{"url":"x"}}]}]}),
    )
    .unwrap();
    assert_eq!(r["vision"], true);
    assert!(r["model"].as_str().unwrap().contains("vl"));
    let big = "x".repeat(20000);
    let r = handle_op(
        "select_nvidia",
        &json!({"messages":[
        {"content":big}],"max_tokens":128}),
    )
    .unwrap();
    assert!(r["prompt_tokens"].as_u64().unwrap() >= 4000);
    assert_eq!(r["model"], "nvidia/nemotron-3-ultra-550b-a55b");
}
#[test]
fn timeout_default_and_override() {
    let r = handle_op("timeout", &json!({"model":"unknown-model"})).unwrap();
    assert_eq!(r["timeout_ms"].as_u64().unwrap(), 20000);
    let r = handle_op(
        "timeout",
        &json!({"model":"m",
        "model_timeouts":{"m":1234}}),
    )
    .unwrap();
    assert_eq!(r["timeout_ms"].as_u64().unwrap(), 1234);
}
#[test]
fn order_models_cooldown_quota_and_pick() {
    let r = handle_op(
        "order_models",
        &json!({"lane":"L",
        "models":["a","b","c"],"cooldown":["L::b"],"quota_down":["L::c"],
        "stats":{}}),
    )
    .unwrap();
    assert_eq!(r["ordered"], json!(["a"]));
    let r = handle_op(
        "order_models",
        &json!({"lane":"L",
        "models":["a","b"],"pick":"b","stats":{}}),
    )
    .unwrap();
    assert_eq!(r["ordered"][0], "b");
    // pick in cooldown is not resurrected
    let r = handle_op(
        "order_models",
        &json!({"lane":"L",
        "models":["a","b"],"cooldown":["L::b"],"pick":"b","stats":{}}),
    )
    .unwrap();
    assert_eq!(r["ordered"], json!(["a"]));
}
#[test]
fn free_catalog_filters_paid_and_nonfree() {
    let r = handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":"x/model:free","pricing":{"prompt":"0","completion":"0"}},
        {"id":"x/paid:free","pricing":{"prompt":"0.1","completion":"0"}},
        {"id":"x/plain","pricing":{"prompt":"0","completion":"0"}},
        {"id":"openrouter/free","pricing":{"prompt":"0","completion":"0"}}]}}),
    )
    .unwrap();
    assert_eq!(r["models"], json!(["x/model:free"]));
}
#[test]
fn unknown_op_rejected() {
    assert!(handle_op("nope", &json!({})).is_err());
}
