use ref_batch_launcher::handle_op;
use serde_json::json;
#[test]
fn plan_exact() {
    let batches: Vec<_> = (0..30).map(|i| json!({"id": i})).collect();
    let o = handle_op(
        "plan",
        &json!({"batches": batches, "max_cloud_workers": 24}),
    )
    .unwrap();
    assert_eq!(o["launch_count"], json!(30));
    assert_eq!(o["selected_workers"], json!(24));
    let o = handle_op("plan", &json!({"batches": [{"id":1},{"id":2}]})).unwrap();
    assert_eq!(o["selected_workers"], json!(2));
}
#[test]
fn command_exact_canonical() {
    let o = handle_op("command", &json!({"batch":{"b":[2],"a":1},"execute":true})).unwrap();
    assert_eq!(
        o["cmd"],
        json!([
            "python3",
            "scripts/groq_goal_delegate.py",
            "--kind",
            "code-slice",
            "--task",
            "{\"a\":1,\"b\":[2]}",
            "--model",
            "llama-3.1-8b-instant",
            "--max-tokens",
            "256",
            "--json",
            "--execute"
        ])
    );
    assert_eq!(o["env_setdefault"], json!({"GROQ_LOAD_DOTENV":"1"}));
    let o = handle_op("command", &json!({"batch":{"x":0.00001}})).unwrap();
    assert_eq!(o["cmd"][5], json!("{\"x\":1e-05}"));
}
#[test]
fn parse_launch_exact() {
    let o = handle_op("parse_launch", &json!({"stdout":"noise\nREPORT_PATH=/tmp/r.json\n","stderr":"warn","returncode":0,"elapsed_ms":12,"batch_size":3,"subreceipt":{"blockers":["b1"]}})).unwrap();
    assert_eq!(o["report_path"], json!("/tmp/r.json"));
    assert_eq!(o["blockers"], json!(["b1"]));
    assert_eq!(o["returncode"], json!(0));
    assert_eq!(o["stdout_tail"], json!("noise\nREPORT_PATH=/tmp/r.json\n"));
    let o = handle_op("parse_launch", &json!({"stdout":"REPORT_PATH=/tmp/r.json"})).unwrap();
    assert_eq!(o["blockers"], json!(["subreceipt_parse_failed"]));
}
#[test]
fn plan_malformed_rejected() {
    let o = handle_op("plan", &json!({"batches": []})).unwrap();
    assert_eq!(o["launch_count"], json!(0));
    assert_eq!(o["selected_workers"], json!(0));
    for m in [json!(0), json!(-1), json!(2.5), json!("4")] {
        assert!(handle_op("plan", &json!({"batches":[{}],"max_cloud_workers":m})).is_err());
    }
    assert!(handle_op("plan", &json!({"batches":[1]})).is_err());
    assert!(handle_op("plan", &json!({})).is_err());
}
#[test]
fn command_malformed_rejected() {
    assert!(handle_op("command", &json!({})).is_err());
    assert!(handle_op("command", &json!({"batch":[1]})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"python":""})).is_err());
    assert!(handle_op("command", &json!({"batch":{},"model":7})).is_err());
    for t in [
        json!(0),
        json!(-1),
        json!(2.5),
        json!("256"),
        json!(1000001),
    ] {
        assert!(handle_op("command", &json!({"batch":{},"max_tokens":t})).is_err());
    }
    assert!(handle_op("command", &json!({"batch":{},"execute":"yes"})).is_err());
}
#[test]
fn parse_launch_malformed_rejected() {
    assert!(handle_op("parse_launch", &json!({"stdout":"x","stderr":7})).is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","returncode":"0"})).is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","returncode":0.5})).is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","elapsed_ms":-1})).is_err());
    assert!(handle_op("parse_launch", &json!({"stdout":"x","batch_size":-1})).is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":"b"}})
    )
    .is_err());
    assert!(handle_op(
        "parse_launch",
        &json!({"stdout":"REPORT_PATH=/r","subreceipt":{"blockers":[7]}})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
