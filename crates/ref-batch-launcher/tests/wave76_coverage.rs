use ref_batch_launcher::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved76() {
    let o = handle_op("plan", &json!({"batches":[{},{}]})).unwrap();
    assert_eq!(o["launch_count"], json!(2));
    assert_eq!(o["selected_workers"], json!(2));
    let o = handle_op("command", &json!({"batch":{"a":1}})).unwrap();
    assert_eq!(o["cmd"][0], json!("python3"));
    assert_eq!(o["cmd"][7], json!("llama-3.1-8b-instant"));
    assert_eq!(o["cmd"][9], json!("256"));
    let o = handle_op("parse_launch", &json!({"stdout":"hi"})).unwrap();
    assert_eq!(o["returncode"], json!(124));
    assert_eq!(o["elapsed_ms"], json!(null));
    assert_eq!(o["batch_size"], json!(null));
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("plan", vec!["batches", "max_cloud_workers"]),
        (
            "command",
            vec!["batch", "python", "model", "max_tokens", "execute"],
        ),
        (
            "parse_launch",
            vec![
                "stdout",
                "stderr",
                "returncode",
                "elapsed_ms",
                "batch_size",
                "subreceipt",
            ],
        ),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo_bounds76() {
    assert!(handle_op("command", &json!({"batch":{},"python":"x".repeat(4097)})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":"a\nb"})).is_err());
    let mut i = json!({"batches":[]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("plan", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first76() {
    let e = handle_op("plan", &json!({"batches":"x","max_cloud_workers":"y"})).unwrap_err();
    assert!(e.message.contains("max_cloud_workers"), "{}", e.message);
    let e = handle_op("command", &json!({"batch":"x","model":42})).unwrap_err();
    assert!(e.message.contains("model"), "{}", e.message);
    let e = handle_op("command", &json!({"batch":"x","execute":"y"})).unwrap_err();
    assert!(e.message.contains("execute"), "{}", e.message);
    let e = handle_op("parse_launch", &json!({"stderr":42})).unwrap_err();
    assert!(e.message.contains("stderr"), "{}", e.message);
    let e = handle_op("parse_launch", &json!({"returncode":"x"})).unwrap_err();
    assert!(e.message.contains("returncode"), "{}", e.message);
    let e = handle_op("parse_launch", &json!({"elapsed_ms":"x"})).unwrap_err();
    assert!(e.message.contains("elapsed_ms"), "{}", e.message);
}
#[test]
fn passthrough_budgets76() {
    // plan batches were cloned out with no depth/node/total-char budget at all
    assert!(handle_op(
        "plan",
        &json!({"batches":[{"a":"x".repeat(600_000)},{"b":"y".repeat(600_000)}]})
    )
    .is_err());
    let mut deep = json!(1);
    for _ in 0..150 {
        deep = json!([deep]);
    }
    assert!(handle_op("plan", &json!({"batches":[{"x":deep}]})).is_err());
    // command batch: node/string caps existed, total chars did not
    assert!(handle_op(
        "command",
        &json!({"batch":{"a":"x".repeat(600_000),"b":"y".repeat(600_000)}})
    )
    .is_err());
    // subreceipt passthrough cloned unbounded apart from blockers
    assert!(handle_op("parse_launch", &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"a":"x".repeat(600_000),"b":"y".repeat(600_000)}})).is_err());
    let mut deep = json!(1);
    for _ in 0..150 {
        deep = json!([deep]);
    }
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"x":deep}})
    )
    .is_err());
}
#[test]
fn guard_property76() {
    let o = handle_op("plan", &json!({"batches":[{},{}],"max_cloud_workers":1})).unwrap();
    assert_eq!(o["selected_workers"], json!(1));
    let o = handle_op("command", &json!({"batch":{"b":1,"a":2}})).unwrap();
    assert_eq!(o["cmd"][5], json!("{\"a\":2,\"b\":1}"));
    let o = handle_op("parse_launch", &json!({"stdout":"x".repeat(5000)})).unwrap();
    assert_eq!(o["stdout_tail"].as_str().unwrap().chars().count(), 2000);
}
