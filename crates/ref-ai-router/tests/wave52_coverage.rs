use ref_ai_router::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // Absent optionals default; pick in cooldown not resurrected; unknown
    // pace name unlimited; free catalog null when none free.
    let r = handle_op(
        "order_models",
        &json!({"lane":"L","models":["a","b"],
        "cooldown":["L::b"],"pick":"b"}),
    )
    .unwrap();
    assert_eq!(r["ordered"], json!(["a"]));
    let r = handle_op("pace", &json!({"name":"other","now_ms":1000})).unwrap();
    assert_eq!(r["take"], json!(true));
    let r = handle_op("free_catalog", &json!({"payload":{"data":[]}})).unwrap();
    assert_eq!(r["models"], json!(null));
    let r = handle_op(
        "tokens_of",
        &json!({"data":{"usage":{"prompt_tokens":3,
        "completion_tokens":4}}}),
    )
    .unwrap();
    assert_eq!(r["tokens"], json!(7));
}
#[test]
fn unknown_fields_and_op_status() {
    assert!(handle_op("timeout", &json!({"model":"m","lane_timeout_mss":5})).is_err());
    assert!(handle_op("select_nvidia", &json!({"messages":[],"max_token":5})).is_err());
    assert!(handle_op("pace", &json!({"name":"kilo","now_ms":0,"statee":{}})).is_err());
    assert!(handle_op("timeout", &json!("m")).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn select_and_timeout_strictness() {
    for bad in [
        json!({}),
        json!({"messages":"hi"}),
        json!({"messages":[7]}),
        json!({"messages":[{"content":7}]}),
        json!({"messages":[{"content":[{"type":"image_url"}]}]}),
        json!({"messages":[{"content":"hi"}],"max_tokens":"128"}),
        json!({"messages":[{"content":"hi"}],"max_tokens":-1}),
        json!({"messages":[{"content":"hi"}],"max_tokens":1.5}),
        json!({"messages":[{"content":"hi"}],"dense_override":7}),
        json!({"messages":[{"content":"hi"}],"dense_override":" "}),
        json!({"messages":[{"role":7,"content":"hi"}]}),
    ] {
        assert!(handle_op("select_nvidia", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"model":" "}),
        json!({"model":" m "}),
        json!({"model":"m","model_timeouts":{"m":"1234"}}),
        json!({"model":"m","model_timeouts":{"m":0}}),
        json!({"model":"m","model_timeouts":7}),
        json!({"model":"m","lane_timeout_ms":-5}),
        json!({"model":"m","lane_timeout_ms":1.5}),
        json!({"model":"m","lane_timeout_ms":999999999u64}),
    ] {
        assert!(handle_op("timeout", &bad).is_err(), "{bad}");
    }
}
#[test]
fn ordering_fail_open_and_invented_pick() {
    // Mistyped cooldown silently emptied: cooled model resurrected.
    assert!(handle_op(
        "order_models",
        &json!({"lane":"L","models":["a","b"],
        "cooldown":"L::b"})
    )
    .is_err());
    assert!(handle_op(
        "order_models",
        &json!({"lane":"L","models":["a"],
        "quota_down":[7]})
    )
    .is_err());
    // Pick not in models was invented at front of ordered list.
    assert!(handle_op(
        "order_models",
        &json!({"lane":"L","models":["a","b"],
        "pick":"zzz"})
    )
    .is_err());
    assert!(handle_op("order_models", &json!({"lane":7,"models":["a"]})).is_err());
    assert!(handle_op("order_models", &json!({"lane":" L","models":["a"]})).is_err());
    assert!(handle_op("order_models", &json!({"lane":"L","models":["a","a"]})).is_err());
    assert!(handle_op("order_models", &json!({"lane":"L","models":[" a"]})).is_err());
    assert!(handle_op("order_models", &json!({"lane":"L","models":["a"],"pick":7})).is_err());
    // Efficiency: dup/blank lane names, mistyped tier/priority/stats.
    for bad in [
        json!({"lanes":[]}),
        json!({"lanes":[{"name":"a"},{"name":"a"}]}),
        json!({"lanes":[{"name":" a"}]}),
        json!({"lanes":[{"tier":"keyed"}]}),
        json!({"lanes":[{"name":"a","tier":7}]}),
        json!({"lanes":[{"name":"a","tier":"Keyed"}]}),
        json!({"lanes":[{"name":"a","priority":"1"}]}),
        json!({"lanes":[{"name":"a","stats":{"latN":"1"}}]}),
        json!({"lanes":[{"name":"a","stats":{"latN":1,"ok":-1,"fail":0}}]}),
        json!({"lanes":[{"name":"a","stats":{"latN":1,"ok":1,"tokTotal":-5}}]}),
    ] {
        assert!(handle_op("efficiency", &bad).is_err(), "{bad}");
    }
    // Unknown stats field silently ignored (typo'd latN = unexplored).
    assert!(handle_op(
        "efficiency",
        &json!({"lanes":[
        {"name":"a","stats":{"latn":1,"ok":1,"tokTotal":10,"latTotalMs":1000}}]})
    )
    .is_err());
    assert!(handle_op(
        "order_models",
        &json!({"lane":"L","models":["a"],
        "stats":{"L::a":{"latN":1,"ok":-1}}})
    )
    .is_err());
}
#[test]
fn catalog_pace_pin_kv_strictness() {
    // Malformed payload indistinguishable from no free models.
    assert!(handle_op("free_catalog", &json!({})).is_err());
    assert!(handle_op("free_catalog", &json!({"payload":{"data":{}}})).is_err());
    // Mistyped modalities fail-open counted as text.
    let r = handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":"x/m:free","pricing":{"prompt":"0","completion":"0"},
         "architecture":{"input_modalities":"image","output_modalities":["text"]}}]}}),
    );
    assert!(r.is_err());
    // Duplicate free ids duplicated in output.
    assert!(handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":"x/m:free","pricing":{"prompt":"0","completion":"0"}},
        {"id":"x/m:free","pricing":{"prompt":"0","completion":"0"}}]}})
    )
    .is_err());
    // Pace typo name = unlimited take (fail-open); mistyped state = full bucket.
    assert!(handle_op("pace", &json!({"name":"kilo ","now_ms":0})).is_err());
    assert!(handle_op("pace", &json!({"name":"Kilo","now_ms":0})).is_err());
    assert!(handle_op("pace", &json!({"name":"kilo","now_ms":"0"})).is_err());
    assert!(handle_op("pace", &json!({"name":"kilo","now_ms":-1})).is_err());
    assert!(handle_op("pace", &json!({"name":"kilo","now_ms":1000,"state":"x"})).is_err());
    assert!(handle_op(
        "pace",
        &json!({"name":"kilo","now_ms":1000,
        "state":{"tokens":"5","updated":0}})
    )
    .is_err());
    assert!(handle_op(
        "pace",
        &json!({"name":"kilo","now_ms":1000,
        "state":{"tokens":-5,"updated":0}})
    )
    .is_err());
    assert!(handle_op(
        "pace",
        &json!({"name":"kilo","now_ms":1000,
        "state":{"tokens":5,"updated":999999}})
    )
    .is_err());
    assert!(handle_op("pin", &json!({"model":" nim/foo ","lanes":["nvidia"]})).is_err());
    assert!(handle_op("pin", &json!({"model":"nim/foo","lanes":[" nvidia"]})).is_err());
    assert!(handle_op(
        "pin",
        &json!({"model":"nim/foo","lanes":["nvidia","nvidia"]})
    )
    .is_err());
    // KV lane: hostless https passed.
    let r = handle_op(
        "validate_kv_lane",
        &json!({"kv":{"name":"ab","baseUrl":"https://@"}}),
    )
    .unwrap();
    assert_eq!(r["ok"], json!(false));
    let r = handle_op(
        "validate_kv_lane",
        &json!({"kv":{"name":"ab","baseUrl":"https://:443"}}),
    )
    .unwrap();
    assert_eq!(r["ok"], json!(false));
}
#[test]
fn tokens_week_caps() {
    assert!(handle_op("tokens_of", &json!({})).is_err());
    assert!(handle_op(
        "tokens_of",
        &json!({"data":{"usage":{"total_tokens":"42"}}})
    )
    .is_err());
    assert!(handle_op("tokens_of", &json!({"data":{"usage":{"total_tokens":-5}}})).is_err());
    assert!(handle_op(
        "tokens_of",
        &json!({"data":{"usage":{"total_tokens":1e30}}})
    )
    .is_err());
    assert!(handle_op("week_start", &json!({})).is_err());
    assert!(handle_op("week_start", &json!({"ts_ms":"0"})).is_err());
    assert!(handle_op("week_start", &json!({"ts_ms":1.5})).is_err());
    assert!(handle_op("week_start", &json!({"ts_ms":i64::MAX})).is_err());
    let msgs: Vec<_> = (0..100_001).map(|_| json!({"content":"x"})).collect();
    assert!(handle_op("select_nvidia", &json!({"messages":msgs})).is_err());
}
